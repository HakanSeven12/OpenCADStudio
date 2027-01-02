//! The raster images, OLE pictures and underlays a view draws.

use super::*;

/// The placement that takes `base`'s image plane onto `clone`'s, read from
/// three of their corners: the affine map the gather applied to an image
/// inside a block reference. `None` for a degenerate quad.
fn image_clone_placement(
    base: &ImageModel,
    clone: &ImageModel,
) -> Option<impl Fn([f64; 3]) -> [f64; 3]> {
    let corner = |m: &ImageModel, i: usize| split_sum(m.corners[i], m.corners_low[i]);
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (b0, k0) = (corner(base, 0), corner(clone, 0));
    let (e1, e2) = (sub(corner(base, 1), b0), sub(corner(base, 2), b0));
    let (f1, f2) = (sub(corner(clone, 1), k0), sub(corner(clone, 2), k0));
    let (a, b, c) = (dot(e1, e1), dot(e1, e2), dot(e2, e2));
    let det = a * c - b * b;
    let spans_plane = det > 1.0e-12 * a * c;
    if !spans_plane {
        return None;
    }
    Some(move |p: [f64; 3]| {
        let d = sub(p, b0);
        let (r1, r2) = (dot(d, e1), dot(d, e2));
        let (u, v) = ((c * r1 - b * r2) / det, (a * r2 - b * r1) / det);
        [0, 1, 2].map(|i| k0[i] + u * f1[i] + v * f2[i])
    })
}

/// Moves a picture of a block definition to where a reference places it.
fn place_image(placed: &mut ImageModel, transform: &document::types::Transform) {
    for (corner, low) in placed.corners.iter_mut().zip(&mut placed.corners_low) {
        let point = document::types::Vector3::new(
            corner[0] as f64 + low[0] as f64,
            corner[1] as f64 + low[1] as f64,
            corner[2] as f64 + low[2] as f64,
        );
        let point = transform.apply(point);
        *corner = [point.x as f32, point.y as f32, point.z as f32];
        *low = [
            (point.x - corner[0] as f64) as f32,
            (point.y - corner[1] as f64) as f32,
            (point.z - corner[2] as f64) as f32,
        ];
    }
    for vertex in &mut placed.verts {
        let point = document::types::Vector3::new(
            vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
            vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
            vertex.pos[2] as f64 + vertex.pos_low[2] as f64,
        );
        let point = transform.apply(point);
        vertex.pos = [point.x as f32, point.y as f32, point.z as f32];
        vertex.pos_low = [
            (point.x - vertex.pos[0] as f64) as f32,
            (point.y - vertex.pos[1] as f64) as f32,
            (point.z - vertex.pos[2] as f64) as f32,
        ];
    }
}

impl Scene {
    pub fn images_arc(&self) -> Arc<Vec<ImageModel>> {
        let images = self.base_images_arc();
        #[cfg(not(target_arch = "wasm32"))]
        if self.session.current_layout == "Model" {
            return self.viewport_display(Handle::NULL, images);
        }
        images
    }

    pub(super) fn base_images_arc(&self) -> Arc<Vec<ImageModel>> {
        let target_block = self.content_render_block_handle();
        let key = (target_block, self.view_walk_sig(target_block));
        {
            let reuse = {
                let cache = self.caches.image_cache.borrow();
                match cache.get(&key) {
                    Some((cached_epoch, arc))
                        if self.category_cache_valid(
                            *cached_epoch,
                            CACHE_CATEGORY_IMAGE,
                            |h| self.affects_image_cache(h),
                        ) =>
                    {
                        Some(Arc::clone(arc))
                    }
                    _ => None,
                }
            };
            if let Some(arc) = reuse {
                // No image changed since — keep it warm, just advance the sync
                // epoch so the next replay window stays short.
                if let Some((e, _)) = self.caches.image_cache.borrow_mut().get_mut(&key) {
                    *e = self.epochs.geometry_epoch;
                }
                return arc;
            }
        }
        let scale = if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        };
        let arc = Arc::new(self.image_models(
            target_block,
            None,
            scale,
            self.annotation_all_visible(),
            None,
        ));
        self.caches.image_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }

    /// Splice a re-delivered raster's fresh model into every cached gathered
    /// image list. The reseed takes no geometry bump — the entity, its draw
    /// order and every wire are untouched — so the lists stay valid and only
    /// their rasters are refreshed; without this the gather would re-walk the
    /// whole drawing on the UI thread right after the view settled (#3339).
    /// A raster replacement changes pixels, size and the triangles the
    /// raster is drawn with (one with a zoomed-in region has the whole
    /// picture and the region in one texture) — the gathered placement, clip
    /// and draw depth stay valid — so lists that are current are patched in
    /// place, an instanced clone (an image inside a block reference) through
    /// the placement its corners give; lists already stale for other
    /// reasons are evicted so the next gather rebuilds them. The sheet of a
    /// layout keeps a list of its own pictures, patched the same way.
    pub fn patch_image_caches(&self, prev_epoch: u64, handles: &[Handle]) {
        self.patch_image_lists(prev_epoch, handles, |_, _| {});
    }

    pub(super) fn patch_image_lists(
        &self,
        prev_epoch: u64,
        handles: &[Handle],
        mut on_patch: impl FnMut(*const Vec<ImageModel>, &Arc<Vec<ImageModel>>),
    ) {
        if handles.is_empty() {
            return;
        }
        let perf = crate::perf::enabled();
        let started = perf.then(iced::time::Instant::now);
        let a = self.patch_image_cache_entries(
            &self.caches.image_cache, prev_epoch, handles, &mut on_patch,
        );
        let b = self.patch_image_cache_entries(
            &self.caches.frozen_image_cache, prev_epoch, handles, &mut on_patch,
        );
        let c = self.patch_paper_sheet_images(prev_epoch, handles);
        let counts = (a.0 + b.0 + c.0, a.1 + b.1 + c.1, a.2 + b.2 + c.2);
        if perf {
            crate::perf_record!(
                "[perf] image-patch   {:>7.2}ms entries={} lists_patched={} evicted={}",
                started.map_or(0.0, |s| s.elapsed().as_secs_f64() * 1000.0),
                counts.0,
                counts.1,
                counts.2,
            );
        }
    }

    /// Returns (entries seen, lists patched, lists evicted for a rebuild).
    fn patch_image_cache_entries<K>(
        &self,
        cache: &RefCell<HashMap<K, AtEpoch<Vec<ImageModel>>>>,
        prev_epoch: u64,
        handles: &[Handle],
        on_patch: &mut impl FnMut(*const Vec<ImageModel>, &Arc<Vec<ImageModel>>),
    ) -> (usize, usize, usize) {
        let epoch = self.epochs.geometry_epoch;
        let mut seen = 0usize;
        let mut patched = 0usize;
        let mut stale = 0usize;
        cache.borrow_mut().retain(|_, (entry_epoch, arc)| {
            seen += 1;
            // A list the patch cannot reason about — one that predates other
            // changes, or holds an instanced clone whose placement its
            // corners do not give — is evicted: the reseed records no geometry change, so the
            // journal replay would otherwise revalidate it with the old pixels.
            if *entry_epoch != prev_epoch || self.holds_unplaceable_clone(arc, handles) {
                stale += 1;
                return false;
            }
            let previous = Arc::as_ptr(arc);
            if self.splice_fresh_images(arc, handles) {
                on_patch(previous, arc);
                *entry_epoch = epoch;
                patched += 1;
            }
            true
        });
        (seen, patched, stale)
    }

    /// The same for the list the sheet of each layout keeps of its own
    /// pictures (`paper_sheet_render_models_for_view`). A sheet whose list
    /// holds none of `handles` is left as it is, whatever its epoch: the
    /// reseed has nothing for it.
    fn patch_paper_sheet_images(
        &self,
        prev_epoch: u64,
        handles: &[Handle],
    ) -> (usize, usize, usize) {
        let epoch = self.epochs.geometry_epoch;
        let mut seen = 0usize;
        let mut patched = 0usize;
        let mut stale = 0usize;
        self.caches.paper_sheet_render_cache
            .borrow_mut()
            .retain(|_, sheet| {
                seen += 1;
                let holds = sheet
                    .images
                    .iter()
                    .any(|model| model.entity.is_some_and(|entity| handles.contains(&entity)));
                if !holds {
                    return true;
                }
                if sheet.epoch != prev_epoch || self.holds_unplaceable_clone(&sheet.images, handles) {
                    stale += 1;
                    return false;
                }
                if self.splice_fresh_images(&mut sheet.images, handles) {
                    sheet.epoch = epoch;
                    patched += 1;
                }
                true
            });
        (seen, patched, stale)
    }

    /// `list` holds one of `handles` as an instanced clone (an image inside
    /// a block reference) whose placement cannot be read back from its
    /// corners (a degenerate quad), so only the gather can place it.
    fn holds_unplaceable_clone(&self, list: &[ImageModel], handles: &[Handle]) -> bool {
        list.iter().any(|model| {
            model.render_instance.is_some()
                && model.entity.is_some_and(|entity| handles.contains(&entity))
                && model.entity.and_then(|entity| self.models.images.get(&entity)).is_some_and(
                    |fresh| image_clone_placement(fresh, model).is_none(),
                )
        })
    }

    /// Gives the entries of `list` that serve `handles` the rasters the scene
    /// has for them now, and drops those whose raster did not come back.
    /// Returns whether the list held any.
    pub(super) fn splice_fresh_images(&self, list: &mut Arc<Vec<ImageModel>>, handles: &[Handle]) -> bool {
        // Even a no-op make_mut would break a viewport's weak source link.
        if !list.iter().any(|m| m.entity.is_some_and(|h| handles.contains(&h))) {
            return false;
        }
        Arc::make_mut(list).retain_mut(|model| {
            let Some(entity) = model.entity else {
                return true;
            };
            if !handles.contains(&entity) {
                return true;
            }
            match self.models.images.get(&entity) {
                Some(fresh) => {
                    model.file_path = fresh.file_path.clone();
                    model.pixels = Arc::clone(&fresh.pixels);
                    model.width = fresh.width;
                    model.height = fresh.height;
                    model.atlas = fresh.atlas;
                    // The triangles go with the texture: they say
                    // which part of it each one draws. A clone's are
                    // placed as the gather placed its corners.
                    let place = model
                        .render_instance
                        .is_some()
                        .then(|| image_clone_placement(fresh, model))
                        .flatten();
                    model.verts.clone_from(&fresh.verts);
                    if let Some(place) = place {
                        for vertex in &mut model.verts {
                            let point = place(split_sum(vertex.pos, vertex.pos_low));
                            (vertex.pos, vertex.pos_low) = split_f64(point);
                        }
                    }
                    true
                }
                None => {
                    // The raster did not come back; the cached list drops
                    // the entry the rebuild would not gather either.
                    false
                }
            }
        });
        true
    }

    /// Image / OLE-frame models owned by `target_block`, optionally dropping
    /// those whose layer is frozen in a content viewport (`frozen`).
    fn image_models(
        &self,
        target_block: Handle,
        frozen: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
    ) -> Vec<ImageModel> {
        let view = ViewSpec {
            all_visible,
            ..self.view_spec(target_block, None, annotation_scale_handle, frozen, viewport)
        };
        self.collect_images(
            &view,
            false,
            |mut image, context, _| {
                image.cuts = image.cuts_among(&context.clips);
                image.turned_cuts = image.turned_cuts_among(&context.turned_clips);
                Some(image)
            },
        )
    }

    pub fn paper_plot_images(&self) -> Vec<crate::scene::project::PlotImage> {
        let scale = if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        };
        let frozen = self.sheet_frozen_layers();
        self.placed_images(
            self.current_layout_block_handle(),
            frozen.as_ref(),
            scale,
            self.annotation_all_visible(),
            None,
            true,
        )
    }

    pub(super) fn placed_images(
        &self,
        target_block: Handle,
        frozen: Option<&HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
        plotting: bool,
    ) -> Vec<crate::scene::project::PlotImage> {
        let view = ViewSpec {
            all_visible,
            ..self.view_spec(target_block, None, annotation_scale_handle, frozen, viewport)
        };
        self.collect_images(
            &view,
            plotting,
            |mut image, context, entity| {
                let turned = image.turned_cuts_among(&context.turned_clips);
                turned.iter().all(|clip| image.cut_by_clip(clip)).then(|| crate::scene::project::PlotImage {
                    clips: image.cuts_among(&context.clips),
                    image,
                    raster_fade: match entity {
                        EntityType::RasterImage(raster) => raster.fade.min(100),
                        // The pictures of a DWF sheet keep their own pixels.
                        EntityType::Underlay(underlay)
                            if crate::entities::underlay::definition(underlay, &self.session.document)
                                .is_some_and(|def| def.underlay_type == document::entities::UnderlayType::Pdf) =>
                        {
                            underlay.fade.min(100)
                        }
                        _ => 0,
                    },
                    region_adjustments: match entity {
                        EntityType::RasterImage(raster) if self.is_region_image(raster) => {
                            Some(crate::media::image_source::RasterAdjust::of(raster))
                        }
                        _ => None,
                    },
                    underlay_page: plotting.then(|| self.underlay_page(entity)).flatten(),
                })
            },
        )
    }

    /// The page a PDF underlay shows in its own colours; `None` for one drawn
    /// with its contrast lowered or in monochrome, and for anything else.
    pub(super) fn underlay_page(&self, entity: &EntityType) -> Option<crate::scene::project::UnderlayPage> {
        use document::entities::{UnderlayDisplayFlags, UnderlayType};
        let EntityType::Underlay(underlay) = entity else {
            return None;
        };
        let def = crate::entities::underlay::definition(underlay, &self.session.document)?;
        if def.underlay_type != UnderlayType::Pdf
            || underlay.contrast < 100
            || underlay.flags.contains(UnderlayDisplayFlags::MONOCHROME)
        {
            return None;
        }
        // The same reading of the page as the raster's.
        let page = crate::entities::underlay::page_of(def).trim().parse::<usize>();
        Some(crate::scene::project::UnderlayPage {
            source: model::pdf_layers::underlay_source(underlay, &def.file_path),
            page: page.unwrap_or(1).max(1) - 1,
            white_clear: underlay
                .flags
                .contains(UnderlayDisplayFlags::ADJUST_FOR_BACKGROUND),
        })
    }

    /// Whether OLEHIDE leaves `entity` out of the views.
    pub fn ole_hidden(&self, entity: &EntityType) -> bool {
        matches!(entity, EntityType::Ole2Frame(ole)
            if crate::entities::ole2frame::hidden(ole, self.display_settings.display_options.ole_hide))
    }

    /// The root entities of `block` that may hold or place a picture or a
    /// fill: all but the plain line, curve, point and text primitives, which
    /// own no content. Found once per geometry epoch and shared by every
    /// view and sheet: the image and fill walks then skip the millions of
    /// lines and labels of a large drawing.
    pub(crate) fn content_walk_targets(&self, block: Handle) -> Arc<rustc_hash::FxHashSet<Handle>> {
        let epoch = self.epochs.geometry_epoch;
        let Some(record) = self
            .session
            .document
            .block_records
            .iter()
            .find(|record| record.handle == block)
        else {
            return Arc::default();
        };
        let count = record.entity_handles.len();
        if let Some((at, len, targets)) = self.caches.content_walk_targets.borrow().get(&block) {
            if *at == epoch && *len == count {
                return Arc::clone(targets);
            }
        }
        let targets: rustc_hash::FxHashSet<Handle> = record
            .entity_handles
            .iter()
            .copied()
            .filter(|&handle| {
                !matches!(
                    self.session.document.get_entity(handle),
                    Some(
                        EntityType::Line(_)
                            | EntityType::Arc(_)
                            | EntityType::Circle(_)
                            | EntityType::Ellipse(_)
                            | EntityType::Spline(_)
                            | EntityType::LwPolyline(_)
                            | EntityType::Polyline2D(_)
                            | EntityType::Polyline3D(_)
                            | EntityType::Point(_)
                            | EntityType::Text(_)
                            | EntityType::Face3D(_)
                            | EntityType::Ray(_)
                            | EntityType::XLine(_)
                    ) | None
                )
            })
            .collect();
        let targets = Arc::new(targets);
        self.caches
            .content_walk_targets
            .borrow_mut()
            .insert(block, (epoch, count, Arc::clone(&targets)));
        targets
    }

    fn collect_images<T>(
        &self,
        view: &ViewSpec,
        plotting: bool,
        mut collect: impl FnMut(ImageModel, &render_graph::InstanceContext, &EntityType) -> Option<T>,
    ) -> Vec<T> {
        let &ViewSpec {
            block: target_block,
            frozen,
            annotation_scale: annotation_scale_handle,
            all_visible,
            style_viewport: viewport,
            ..
        } = view;
        if self.models.images.is_empty() {
            return Vec::new();
        }
        let depth_map = self.draw_depth_map();
        let visibility_reveal = if plotting {
            HashSet::default()
        } else {
            self.visibility_reveal_handles()
        };
        // Plot/export passes draw the drawing as stored, not as walked;
        // live renders get the walk only when they show the interaction space.
        let layer_walk = (!plotting)
            .then(|| self.render_space_layer_walk(target_block, viewport))
            .flatten();
        let graph = render_graph::RenderSceneGraph::new(
            &self.session.document,
            frozen,
            annotation_scale_handle,
            all_visible,
            depth_map.as_ref(),
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&visibility_reveal)
        .with_revealed((!plotting).then_some(&self.session.visibility.revealed))
        .with_layer_walk(layer_walk)
        .with_annotation_scale(self.display_settings.annotation_scale)
        .with_viewport(viewport);
        let mut models = Vec::new();
        let mut image_sources = rustc_hash::FxHashMap::default();
        let root = if self.block_edit.block_edit_block.is_none() {
            viewport.map(|viewport| render_graph::SceneRoot::Viewport {
                paper_block: self.current_layout_block_handle(),
                viewport,
                model_block: target_block,
            })
        } else {
            None
        }
        .unwrap_or_else(|| self.render_scene_root(target_block));
        let mut image_block_memo = std::collections::HashMap::new();
        let targets = self.content_walk_targets(root.content_block());
        graph.walk_root_filtered(
            root,
            Some(&targets),
            |entity, context| {
                if plotting
                    && self
                        .session.document
                        .layers
                        .get(&context.effective_layer(&entity.common().layer))
                        .is_some_and(|layer| !layer.is_plottable)
                {
                    return false;
                }
                self.image_walk_enters(entity, context, plotting, &mut image_block_memo)
            },
            |entity, context| {
                let handle = entity.common().handle;
                let Some(model) = self.models.images.get(&handle) else {
                    return;
                };
                if self.ole_hidden(entity) {
                    return;
                }
                // A plot draws a PDF underlay's page at print resolution, not
                // at the resolution it is shown at (#2822). An image with a
                // region decoder plots from its whole picture (the screen's
                // texture packs the part in view below it); the PDF export
                // reads the part on the sheet again at the plot resolution.
                let print_model = || match entity {
                    EntityType::RasterImage(raster) if self.is_region_image(raster) => {
                        ImageModel::from_raster_image(raster)
                    }
                    _ => self.print_underlay_image(entity),
                };
                let mut placed = plotting
                    .then(print_model)
                    .flatten()
                    .unwrap_or_else(|| model.clone());
                // On a sheet the picture is scaled by the paper view: sample
                // it smoothly instead of as enlarged pixels.
                if !plotting && self.session.current_layout != "Model" {
                    placed.pixelated = false;
                }
                // Stamp the real handle: a seed can build the model before
                // the entity's handle is assigned, so the builder cannot.
                placed.entity = Some(handle);
                if context.is_instanced() {
                    place_image(&mut placed, &context.transform);
                    let matrix = &context.transform.matrix.m;
                    let linear: [u64; 9] =
                        std::array::from_fn(|i| matrix[i / 3][i % 3].to_bits());
                    let source_id = *image_sources
                        .entry((handle.value(), linear))
                        .or_insert_with(crate::scene::model::instance_model::next_source_id);
                    placed.render_instance =
                        Some(crate::scene::model::instance_model::RenderInstance {
                            source_id,
                            translation: [matrix[0][3], matrix[1][3], matrix[2][3]],
                        });
                }
                if !plotting
                    && self.visibility_revealed(if context.is_instanced() {
                        context.root_handle
                    } else {
                        handle
                    })
                {
                    placed.opacity *= 0.3;
                }
                placed.draw_depth = context.draw_depth(handle, depth_map.as_ref());
                placed.backdrop = backdrop::is_backdrop_in(entity, &context.insert_path);
                models.extend(collect(placed, context, entity));
            },
        );
        models
    }

    /// Whether the picture walk goes into `entity`: a picture of its own, or
    /// one that places a block holding pictures.
    fn image_walk_enters(
        &self,
        entity: &EntityType,
        context: &render_graph::InstanceContext,
        plotting: bool,
        image_block_memo: &mut std::collections::HashMap<String, bool>,
    ) -> bool {
        let is_image = |entity: &EntityType| self.models.images.contains_key(&entity.common().handle);
        if context.is_instanced() {
            return render_graph::member_leads_to_kind(
                &self.session.document,
                entity,
                image_block_memo,
                &is_image,
            );
        }
        if self.picture_hidden(entity)
            || (plotting
                && self
                    .session
                    .visibility
                    .object_isolation
                    .hides(entity.common().handle))
        {
            return false;
        }
        // Skip the placements of blocks that hold no picture, as the
        // hatch walk does: they are most of a large drawing.
        let block_uses: Vec<_> =
            render_graph::entity_render_block_uses(&self.session.document, entity, 1.0)
                .into_iter()
                .filter(|block_use| block_use.active)
                .collect();
        block_uses.is_empty()
            || block_uses.into_iter().any(|block_use| {
                render_graph::block_contains_kind(
                    &self.session.document,
                    &block_use.insert.block_name,
                    image_block_memo,
                    &is_image,
                )
            })
    }

    /// Images owned by the active paper layout block only. The full-canvas
    /// sheet viewport uses this so model-block images don't bleed onto the
    /// paper sheet (mirrors `paper_canvas_hatches`).
    pub fn paper_sheet_images(&self) -> Arc<Vec<ImageModel>> {
        let layout_block = self.current_layout_block_handle();
        let frozen = self.sheet_frozen_layers();
        Arc::new(self.image_models(
            layout_block,
            frozen.as_ref(),
            self.session.paper_annotation_scale_handle(),
            self.annotation_all_visible(),
            None,
        ))
    }

    /// Image / OLE models for a content viewport, with its frozen layers removed.
    pub fn images_for_viewport(
        &self,
        viewport: Handle,
        frozen: &HashSet<Handle>,
    ) -> Arc<Vec<ImageModel>> {
        if viewport.is_null() && frozen.is_empty() {
            return self.images_arc();
        }
        let images = self.base_images_for_viewport(viewport, frozen);
        #[cfg(not(target_arch = "wasm32"))]
        let images = self.viewport_display(viewport, images);
        images
    }

    pub(super) fn base_images_for_viewport(
        &self,
        viewport: Handle,
        frozen: &HashSet<Handle>,
    ) -> Arc<Vec<ImageModel>> {
        let target_block = self.content_render_block_handle();
        let scale = self.viewport_scale_handle(viewport).filter(|_| self.solids_follow_scale());
        let all_visible = self.annotation_all_visible();
        let context_sig = scale.map_or(0, |handle| handle.value())
            ^ u64::from(all_visible).rotate_left(61)
            ^ self.viewport_style_key(Some(viewport)).rotate_left(23);
        // The walked (interaction) viewport must not share its build with a
        // frozen-set twin that renders un-walked.
        let layer_walk =
            self.render_space_layer_walk(target_block, (!viewport.is_null()).then_some(viewport));
        let sig = Self::frozen_layers_sig(frozen) ^ context_sig ^ Self::layer_walk_sig(layer_walk);
        let key = (target_block, sig);
        // Kept across edits that touch no image, as the model-space list is.
        let reuse = match self.caches.frozen_image_cache.borrow().get(&key) {
            Some((e, arc))
                if self.category_cache_valid(*e, CACHE_CATEGORY_IMAGE, |h| {
                    self.affects_image_cache(h)
                }) =>
            {
                Some(Arc::clone(arc))
            }
            _ => None,
        };
        if let Some(arc) = reuse {
            if let Some((e, _)) = self.caches.frozen_image_cache.borrow_mut().get_mut(&key) {
                *e = self.epochs.geometry_epoch;
            }
            return arc;
        }
        let arc = Arc::new(self.image_models(
            target_block,
            Some(frozen),
            scale,
            all_visible,
            Some(viewport),
        ));
        self.caches.frozen_image_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }
}
