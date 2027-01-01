//! The fills of a space: its own hatches and those the block references draw.

use super::*;

/// Fills with the top-level object that draws each.
type HostedFills = Vec<(Handle, HatchModel)>;

/// Which fills placed through references a walk returns, and how.
#[derive(Clone, Copy, Default)]
pub(in crate::scene) struct FillWalk<'a> {
    /// The fills of a selected reference take the selection colour.
    pub(in crate::scene) tint_selected: bool,
    /// `Some`: only the fills these references place.
    pub(in crate::scene) targets: Option<&'a rustc_hash::FxHashSet<Handle>>,
    /// Also the references hidden while their preview is drawn.
    pub(in crate::scene) include_preview_hidden: bool,
    /// The stored drawing for a plot, without what only the screen shows.
    pub(in crate::scene) plot_only: bool,
}

impl Scene {
    /// Whether the resident hatch set draws `handle`'s own fill.
    pub(in crate::scene) fn hatch_fill_shown(
        &self,
        handle: Handle,
        target_block: Handle,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
    ) -> bool {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return true;
        };
        // SOLID already renders through its WCS-aware fill triangles.
        // Its cached HatchModel is an XY-only plot fallback; sending
        // that to the screen too adds a flattened, grip-less copy at
        // z=0 for elevated or angled geometry (#617).
        if matches!(entity, EntityType::Solid(_)) {
            return false;
        }
        let c = entity.common();
        if self.display_entity_invisible(c)
            || self.entity_temporarily_hidden(handle)
            || self.entity_layer_hidden(handle, &c.layer)
            || crate::scene::annotative::annotative_offscale_for(
                &self.session.document,
                c,
                annotation_scale_handle,
                all_visible,
            )
        {
            return false;
        }
        // Per-viewport layer freeze: a content viewport that freezes
        // this layer hides its fills too, not just its wires.
        if self.entity_layer_frozen_in(handle, &c.layer, frozen) {
            return false;
        }
        // Reject block-defn-only hatches (entities owned by a
        // BLOCK record that's neither model nor a paper layout
        // block) — the scene graph emits only their laid-out copies.
        self.belongs_to_visible_block(handle, c.owner_handle, target_block)
    }

    /// Solid backdrop for a hatch's HATCHBACKGROUNDCOLOR, drawn behind `fill`;
    /// `style` is the fill's resolved (colour, ACI), which ByBlock takes.
    pub(in crate::scene) fn hatch_backdrop(
        &self,
        dxf: &DxfHatch,
        fill: &HatchModel,
        style: ([f32; 4], u8),
        viewport: Option<Handle>,
    ) -> Option<HatchModel> {
        let bg = crate::entities::hatch::background_color(dxf)?;
        let mut b = fill.clone();
        b.pattern = model::hatch_model::HatchPattern::Solid;
        // ByLayer / ByBlock backgrounds resolve through the normal style chain
        // instead of the raw ACI table (#415).
        let (bg_color, bg_aci) = match bg {
            document::types::Color::ByLayer => {
                // The index a plot style table maps, of the colour the layer
                // has in this viewport.
                let mut common = dxf.common.clone();
                common.color = document::types::Color::ByLayer;
                let aci = crate::scene::view::render::render_style_for_common_viewport(
                    &self.session.document,
                    &common,
                    viewport,
                )
                .4;
                (
                    crate::scene::view::render::layer_render_style_viewport(
                        &self.session.document,
                        &dxf.common.layer,
                        viewport,
                    )
                    .color,
                    aci,
                )
            }
            document::types::Color::ByBlock => style,
            document::types::Color::Index(index) => {
                let color = document::types::Color::Index(index);
                (crate::scene::convert::tess_util::aci_to_rgba(&color), index)
            }
            other => (crate::scene::convert::tess_util::aci_to_rgba(&other), 0),
        };
        b.color = bg_color;
        b.aci = bg_aci;
        b.name = "SOLID".into();
        Some(b)
    }

    /// LAYLOCKFADECTL on a fill: its colour, a gradient's second colour and
    /// its backdrop fade toward the background, as the lines on a locked
    /// layer do (`layer_lock_fade`).
    fn fade_locked_fill(&self, model: &mut HatchModel, backdrop: Option<&mut HatchModel>, bg: [f32; 4]) {
        use crate::scene::cache::block_cache::layer_lock_fade;
        let options = self.display_settings.display_options;
        model.color = layer_lock_fade(model.color, bg, options);
        if let model::hatch_model::HatchPattern::Gradient { color2, .. } = &mut model.pattern {
            *color2 = layer_lock_fade(*color2, bg, options);
        }
        if let Some(backdrop) = backdrop {
            backdrop.color = layer_lock_fade(backdrop.color, bg, options);
        }
    }

    /// `model` synced to its entity's current display style: the fill and
    /// its optional background (HATCHBACKGROUNDCOLOR) backdrop.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::scene) fn synced_hatch_model(
        &self,
        handle: Handle,
        model: &HatchModel,
        annotation_scale_handle: Option<Handle>,
        viewport: Option<Handle>,
        hatch_bg: [f32; 4],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        tint_selected: bool,
    ) -> (Option<HatchModel>, HatchModel) {
        let contextual = self.session.document.get_entity(handle).map(|entity| {
            crate::scene::annotative::entity_for_annotation_context(
                &self.session.document,
                entity,
                annotation_scale_handle,
            )
        });
        let entity = contextual.as_deref();
        let mut m = match entity {
            Some(EntityType::Hatch(dxf))
                if crate::scene::annotative::active_object_context_for_scale(
                    &self.session.document,
                    handle,
                    annotation_scale_handle,
                )
                .is_some() =>
            {
                Self::hatch_model_from_dxf(dxf, model.color).unwrap_or_else(|| model.clone())
            }
            _ => model.clone(),
        };
        // Optional solid backdrop drawn behind the pattern/gradient when
        // the hatch carries a HATCHBACKGROUNDCOLOR. Same draw_depth +
        // emitted first so LessEqual layering keeps it underneath.
        let mut backdrop: Option<HatchModel> = None;
        if let Some(e) = entity {
            let mut style =
                crate::scene::view::render::render_style_for_viewport(&self.session.document, e, viewport);
            style.0 = crate::scene::view::render::adapt_to_bg(style.0, hatch_bg);
            m.aci = style.4;
            m.line_weight_px = style.3;
            // Gradient RGB comes from its own colour stops, while
            // transparency remains an entity property shared by both
            // stops. Solid/pattern fills take the complete style.
            if matches!(m.pattern, model::hatch_model::HatchPattern::Gradient { .. }) {
                m.set_alpha(style.0[3]);
            } else {
                m.color = style.0;
            }
            if let EntityType::Hatch(dxf) = e {
                backdrop = self.hatch_backdrop(dxf, &m, (style.0, style.4), viewport);
                match &mut m.pattern {
                    // Pattern built from the hatch's own stored lines is
                    // already final (scale 1 / angle 0) — don't re-apply
                    // pattern_scale/angle. Only the catalog-derived path
                    // (empty stored lines) needs the override.
                    model::hatch_model::HatchPattern::Pattern(_)
                        if dxf.pattern.lines.is_empty() =>
                    {
                        m.angle_offset = dxf.pattern_angle as f32;
                        m.scale = dxf.pattern_scale as f32;
                    }
                    model::hatch_model::HatchPattern::Gradient {
                        angle_deg, shift, ..
                    } => {
                        *angle_deg = dxf.gradient_color.angle.to_degrees() as f32;
                        *shift = dxf.gradient_color.shift as f32;
                    }
                    model::hatch_model::HatchPattern::Pattern(_)
                    | model::hatch_model::HatchPattern::Solid => {}
                }
            }
        }
        if entity.is_some_and(|e| crate::scene::view::render::layer_locked(&self.session.document, e)) {
            self.fade_locked_fill(&mut m, backdrop.as_mut(), hatch_bg);
        }
        m.color = self.count_color(handle, m.color, self.current_bg());
        if let Some(b) = &mut backdrop {
            b.color = self.count_color(handle, b.color, self.current_bg());
        }
        if tint_selected && self.session.selection_set.selected.contains(&handle) {
            m.color = [0.15, 0.55, 1.00, m.color[3]];
        }
        let d = depth_map.get(&handle.value()).map_or(0.0, |d| d[0]);
        m.draw_depth = d;
        if let Some(b) = &mut backdrop {
            b.draw_depth = d;
        }
        (backdrop, m)
    }

    pub(in crate::scene) fn synced_hatch_models(&self, spec: &ViewSpec, tint_selected: bool) -> Vec<HatchModel> {
        self.synced_hatch_models_hosted(spec, tint_selected).0
    }

    /// `synced_hatch_models` plus, for every model, the top-level reference
    /// that draws it (`Handle::NULL` for a fill drawn directly), index for
    /// index.
    pub(in crate::scene) fn synced_hatch_models_hosted(
        &self,
        spec: &ViewSpec,
        tint_selected: bool,
    ) -> (Vec<HatchModel>, Vec<Handle>) {
        let ViewSpec {
            block: target_block,
            bg: hatch_bg,
            anno_override: _,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen,
            style_viewport: viewport,
        } = *spec;
        // synced_hatch_models is cached on geometry_epoch and the GPU
        // upload is keyed on geometry_epoch only (see render.rs — hatch
        // buffers are "static"). Don't view-cull here; the per-frame
        // state in compute_hatch_lod handles the frustum cull and the dot of
        // a fill under 2 px at draw time, which keeps the GPU upload set stable
        // across pan/zoom.
        //
        // Every content viewport supplies the block it renders. Do not depend
        // on camera/frustum culling to separate paper and model coordinates:
        // overlapping coordinates otherwise make foreign fills visible.
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let depth_map = self.draw_depth_map();
        let constraint_display = (self.constraint_shading_active()
            && self.block_edit.block_edit_block == Some(target_block))
        .then(|| {
            (
                self.block_constraint_report(target_block),
                self.constraint_palette(),
            )
        });
        let (mut models, mut hosts): (Vec<_>, Vec<_>) = self
            .models.hatches
            .iter()
            .filter(|(&handle, _)| {
                self.hatch_fill_shown(
                    handle,
                    target_block,
                    frozen,
                    annotation_scale_handle,
                    all_visible,
                )
            })
            .flat_map(|(&handle, model)| {
                let (backdrop, mut model) = self.synced_hatch_model(
                    handle,
                    model,
                    annotation_scale_handle,
                    viewport,
                    hatch_bg,
                    &depth_map,
                    tint_selected,
                );
                if let Some((report, palette)) = &constraint_display {
                    if let Some(mut color) = self.constraint_display_color(report, handle, palette)
                    {
                        color[3] = model.color[3];
                        model.color = color;
                        if let crate::scene::model::hatch_model::HatchPattern::Gradient {
                            color2,
                            ..
                        } = &mut model.pattern
                        {
                            *color2 = color;
                        }
                    }
                }
                backdrop
                    .into_iter()
                    .chain(std::iter::once(model))
                    .map(move |model| (model, handle))
            })
            .unzip();

        let direct_ms = crate::perf::elapsed_ms(started);
        let direct = models.len();
        // Background for adapting block-child hatch colours at the leaf (#221).
        // Instanced/owned hatch leaves are produced by the shared scene graph.
        for (host, model) in self
            .instanced_fills_for_scale(spec, tint_selected)
            .iter()
        {
            hosts.push(*host);
            models.push(model.clone());
        }

        // Wide polyline bands remain on the wire path, including inside block
        // instances; the graph does not reclassify them as hatch fills.
        if started.is_some() {
            crate::perf_record!(
                "[perf] hatch-models-detail direct={direct} {direct_ms:.1}ms instanced={} total={:.1}ms",
                models.len() - direct,
                crate::perf::elapsed_ms(started)
            );
        }
        (models, hosts)
    }

    /// Fills placed through references, as `synced_hatch_models` draws them.
    /// The last walk under the same inputs at another scale is reused for
    /// every reference the scale does not reach; only those are walked again.
    fn instanced_fills_for_scale(
        &self,
        spec: &ViewSpec,
        tint_selected: bool,
    ) -> std::sync::Arc<Vec<(Handle, HatchModel)>> {
        let ViewSpec {
            block: target_block,
            bg: hatch_bg,
            anno_override: _,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen,
            style_viewport: viewport,
        } = *spec;
        use std::hash::{Hash, Hasher};
        let mut hasher = rustc_hash::FxHasher::default();
        (
            target_block,
            // The layer walk is the one input the active layout changes: a
            // sheet showing the same model reuses the walk of another.
            Self::layer_walk_sig(self.render_space_layer_walk(target_block, viewport)),
            hatch_bg.map(f32::to_bits),
            tint_selected,
            frozen.map(Self::frozen_layers_sig),
            all_visible,
            // A viewport changes its fills only through layer overrides.
            viewport.filter(|_| self.viewport_style_key(viewport) != 0),
            // Only a tinted walk depends on the selection.
            tint_selected.then(|| self.selected_hatch_sig()),
        )
            .hash(&mut hasher);
        let inputs = hasher.finish();
        let walk = |targets: Option<&rustc_hash::FxHashSet<Handle>>| {
            self.instanced_hatch_models_hosted_for_document(
                &self.session.document,
                spec,
                FillWalk { tint_selected, targets, ..FillWalk::default() },
            )
        };
        // Still the walk's answer while no fill and no reference changed, as
        // the viewport fill cache judges it (a new viewport is such an edit).
        let last = self.memos.instanced_fills.borrow().get(&inputs).and_then(|last| {
            self.category_cache_valid(
                    last.epoch,
                    crate::scene::CACHE_CATEGORY_HATCH | crate::scene::CACHE_CATEGORY_INSERT_HATCH,
                    |h| {
                        self.models.hatches.contains_key(&h)
                            || matches!(self.session.document.get_entity(h), Some(EntityType::Insert(_)))
                    },
                )
            .then(|| (last.scale, std::sync::Arc::clone(&last.fills)))
        });
        let fills = match last {
            Some((scale, fills)) if scale == annotation_scale_handle => return fills,
            Some((_, fills)) => {
                let started = crate::perf::enabled().then(iced::time::Instant::now);
                let reached = self.scale_reaching_blocks();
                let document = &self.session.document;
                let mut affected: rustc_hash::FxHashSet<Handle> = rustc_hash::FxHashSet::default();
                if let Some(record) = document.block_records.iter().find(|record| record.handle == target_block) {
                    for &handle in &record.entity_handles {
                        if let Some(entity @ EntityType::Insert(insert)) = document.get_entity(handle) {
                            if reached.contains(&insert.block_name.to_ascii_uppercase())
                                || crate::scene::annotative::is_annotative(document, entity)
                            {
                                affected.insert(handle);
                            }
                        }
                    }
                }
                let mut derived: Vec<(Handle, HatchModel)> =
                    fills.iter().filter(|(host, _)| !affected.contains(host)).cloned().collect();
                if !affected.is_empty() {
                    derived.extend(walk(Some(&affected)));
                }
                if let Some(started) = started {
                    crate::perf_record!(
                        "[perf] fills-derive {:.1}ms affected={} kept={} total={}",
                        crate::perf::elapsed_ms(Some(started)),
                        affected.len(),
                        fills.len(),
                        derived.len()
                    );
                }
                derived
            }
            None => match self.fills_from_unfrozen(spec, tint_selected, &walk) {
                // Not kept: the unfrozen fills are, and this costs a filter.
                Some(fills) => return std::sync::Arc::new(fills),
                None => {
                    if crate::perf::enabled() {
                        crate::perf_record!(
                            "[perf] fills-walk full inputs={inputs:x} known={}",
                            self.memos.instanced_fills.borrow().len()
                        );
                    }
                    let targets =
                        self.content_walk_targets(self.render_scene_root(target_block).content_block());
                    walk(Some(&targets))
                }
            },
        };
        let fills = std::sync::Arc::new(fills);
        let mut memo = self.memos.instanced_fills.borrow_mut();
        // One per source drawn (the sheet's own fills and its viewports');
        // a bound keeps abandoned ones from piling up. The model's own walk
        // serves every sheet: it goes last.
        if memo.len() >= 8 && !memo.contains_key(&inputs) {
            memo.retain(|_, walk| walk.model);
            if memo.len() >= 8 {
                memo.clear();
            }
        }
        memo.insert(
            inputs,
            crate::scene::InstancedFills {
                epoch: self.epochs.geometry_epoch,
                scale: annotation_scale_handle,
                fills: std::sync::Arc::clone(&fills),
                model: frozen.is_none_or(|frozen| frozen.is_empty())
                    && target_block == self.model_space_block_handle(),
            },
        );
        fills
    }

    /// A view freezing layers draws the fills of the same view with nothing
    /// frozen, less the references the frozen layers reach, which are walked
    /// again with the layers frozen: the walk of every reference is the
    /// bulk of the time a sheet takes to show its viewports.
    ///
    /// `None` when the view freezes nothing, overrides a layer's style, or
    /// the layer index is not built: the full walk answers it then.
    fn fills_from_unfrozen(
        &self,
        spec: &ViewSpec,
        tint_selected: bool,
        walk: &dyn Fn(Option<&rustc_hash::FxHashSet<Handle>>) -> HostedFills,
    ) -> Option<HostedFills> {
        let frozen = spec.frozen.filter(|frozen| !frozen.is_empty())?;
        if self.viewport_style_key(spec.style_viewport) != 0 {
            return None;
        }
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let (hidden, changed, _) = self.frozen_view_hidden(frozen, &[])?;
        let unfrozen = self.instanced_fills_for_scale(&ViewSpec { frozen: None, ..*spec }, tint_selected);
        let mut affected: rustc_hash::FxHashSet<Handle> = (*hidden).clone();
        affected.extend(changed.iter().copied());
        let mut fills: Vec<(Handle, HatchModel)> =
            unfrozen.iter().filter(|(host, _)| !affected.contains(host)).cloned().collect();
        let kept = fills.len();
        fills.extend(walk(Some(&affected)));
        if let Some(started) = started {
            crate::perf_record!(
                "[perf] fills-unfrozen {:.1}ms affected={} kept={kept} total={}",
                crate::perf::elapsed_ms(Some(started)),
                affected.len(),
                fills.len()
            );
        }
        Some(fills)
    }

    /// Fresh fills for just the given INSERTs (as `synced_hatch_models`
    /// would produce them), each with its host reference.
    pub(in crate::scene) fn hatch_models_for_hosts(
        &self,
        target_block: Handle,
        hosts: &rustc_hash::FxHashSet<Handle>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
    ) -> Vec<(Handle, HatchModel)> {
        let view = ViewSpec {
            all_visible,
            ..self.view_spec(target_block, None, annotation_scale_handle, None, None)
        };
        self.instanced_hatch_models_hosted_for_document(
            &self.session.document,
            &view,
            FillWalk { targets: Some(hosts), ..FillWalk::default() },
        )
    }

    pub(super) fn layer_plottable_in_context(
        &self,
        entity: &EntityType,
        context: &crate::scene::render_graph::InstanceContext,
    ) -> bool {
        let layer = context.effective_layer(&entity.common().layer);
        self.session.document
            .layers
            .get(&layer)
            .map(|layer| layer.is_plottable)
            .unwrap_or(true)
    }

    /// Build live hatch overlays for INSERT grip previews. The edited INSERT
    /// is intentionally hidden from the resident scene while its current
    /// document entity moves, so include that hidden target and reuse the full
    /// block-expansion path for nested inserts, inherited styles and XCLIP.
    /// [`Self::preview_insert_hatch_models`] tinted as selected, taken from
    /// the untinted walk of the whole space (memoized across selections)
    /// instead of walking every selected reference again: SELECT ALL walked
    /// every reference holding a fill (~100 ms).
    pub(in crate::scene) fn selected_insert_hatch_models(&self, handles: &[Handle]) -> Vec<HatchModel> {
        if !self.previews.preview_hidden.is_empty() {
            return self.preview_insert_hatch_models(handles);
        }
        let targets: rustc_hash::FxHashSet<Handle> = handles.iter().copied().collect();
        if targets.is_empty() {
            return Vec::new();
        }
        let frozen = self.interaction_frozen_set();
        let fills = self.instanced_fills_for_scale(&self.interaction_view_spec(&frozen), false);
        fills
            .iter()
            .filter(|(host, _)| targets.contains(host))
            .map(|(_, model)| {
                let mut model = model.clone();
                model.color = [0.15, 0.55, 1.00, model.color[3]];
                model
            })
            .collect()
    }

    pub(in crate::scene) fn preview_insert_hatch_models(&self, handles: &[Handle]) -> Vec<HatchModel> {
        let targets: rustc_hash::FxHashSet<Handle> = handles
            .iter()
            .copied()
            .filter(|&handle| {
                matches!(
                    self.session.document.get_entity(handle),
                    Some(EntityType::Insert(_))
                )
            })
            .collect();
        if targets.is_empty() {
            return Vec::new();
        }
        let frozen = self.interaction_frozen_set();
        let spec = self.interaction_view_spec(&frozen);
        self.instanced_hatch_models_for_document(
            &self.session.document,
            &spec,
            FillWalk {
                tint_selected: true,
                targets: Some(&targets),
                include_preview_hidden: true,
                plot_only: false,
            },
        )
    }

    /// [`Self::instanced_hatch_models_hosted_for_document`] without the
    /// references.
    pub(in crate::scene) fn instanced_hatch_models_for_document(
        &self,
        document: &Document,
        view: &ViewSpec,
        walk: FillWalk,
    ) -> Vec<HatchModel> {
        self.instanced_hatch_models_hosted_for_document(document, view, walk)
            .into_iter()
            .map(|(_, model)| model)
            .collect()
    }

    /// Materialize hatch leaves reached through visible scene containers in
    /// the block of `view`, with transforms and inherited styles already
    /// resolved. Each model comes with the top-level reference that draws it,
    /// so a later edit of one reference can replace just its fills.
    ///
    /// Shared by the on-screen hatch set (`synced_hatch_models`) and the
    /// paper/export hatch set (`paper_canvas_hatches`) so a plot draws
    /// block-internal hatches identically to the viewport.
    ///
    /// Pure black/white leaf colours adapt to the background of `view`.
    pub(in crate::scene) fn instanced_hatch_models_hosted_for_document(
        &self,
        document: &Document,
        view: &ViewSpec,
        walk: FillWalk,
    ) -> HostedFills {
        let ViewSpec {
            block: layout_block,
            bg: hatch_bg,
            ..
        } = *view;
        let FillWalk { tint_selected, plot_only, .. } = walk;
        let constraint_display = (!plot_only
            && self.constraint_shading_active()
            && self.block_edit.block_edit_block == Some(layout_block))
        .then(|| {
            (
                self.block_constraint_report(layout_block),
                self.constraint_palette(),
            )
        });
        let depth_map = self.draw_depth_map();
        let mut models = Vec::new();
        let mut hatch_sources = rustc_hash::FxHashMap::default();
        self.walk_placed_hatches(document, view, walk, |entity, source_hatch, context| {
            let style = context.style_for(document, entity);
            let color = crate::scene::view::render::adapt_to_bg(style.0, hatch_bg);

            let mut hatch = source_hatch.clone();
            crate::entities::hatch::place_hatch(&mut hatch, &context.transform);
            let Some(mut model) = Self::hatch_model_from_dxf(&hatch, color) else {
                return;
            };
            model.entity = Some(source_hatch.common.handle);
            model.effective_layer = Some(std::sync::Arc::from(
                context.effective_layer(&source_hatch.common.layer),
            ));
            if !plot_only {
                self.dress_placed_fill(document, &mut model, context, hatch_bg);
            }
            if let Some((report, palette)) = &constraint_display {
                if let Some(color) =
                    self.constraint_display_color(report, context.root_handle, palette)
                {
                    shade_whole_fill(&mut model, color);
                }
            }
            model.aci = style.4;
            model.line_weight_px = style.3;
            model.draw_depth =
                context.draw_depth(source_hatch.common.handle, depth_map.as_ref());
            if !pick::xclip::clip_hatch(&mut model, &context.clips, &context.turned_clips) {
                return;
            }
            model.color = self.count_color(context.root_handle, model.color, hatch_bg);
            if tint_selected && self.session.selection_set.selected.contains(&context.root_handle) {
                model.color = [0.15, 0.55, 1.00, model.color[3]];
            }
            model.render_instance = Some(placed_instance(
                source_hatch.common.handle,
                context,
                &model,
                &mut hatch_sources,
            ));
            models.push((context.root_handle, model));
        });
        models
    }

    /// The hatches that the block references on screen show, each where its
    /// reference puts it. One that a clipped reference cuts is left out.
    // ponytail: a cut hatch has no stored boundary that fits what shows; clip
    // the paths exactly if measuring one is ever asked for.
    pub fn placed_hatches(&self) -> Vec<document::entities::Hatch> {
        let frozen = self.interaction_frozen_set();
        let spec = self.interaction_view_spec(&frozen);
        let walk = FillWalk {
            tint_selected: false,
            targets: None,
            include_preview_hidden: true,
            plot_only: false,
        };
        let mut placed = Vec::new();
        self.walk_placed_hatches(&self.session.document, &spec, walk, |_, source, context| {
            let mut hatch = source.clone();
            crate::entities::hatch::place_hatch(&mut hatch, &context.transform);
            if !context.clips.is_empty() || !context.turned_clips.is_empty() {
                let Some(mut model) = Self::hatch_model_from_dxf(&hatch, [0.0; 4]) else { return };
                let whole = model.boundary.len();
                if !pick::xclip::clip_hatch(&mut model, &context.clips, &context.turned_clips)
                    || model.boundary.len() != whole
                {
                    return;
                }
            }
            placed.push(hatch);
        });
        placed
    }

    /// Calls `leaf` with every hatch that a block reference in the block of
    /// `view` shows, and with where it stands.
    fn walk_placed_hatches(
        &self,
        document: &Document,
        view: &ViewSpec,
        walk: FillWalk,
        mut leaf: impl FnMut(
            &EntityType,
            &document::entities::Hatch,
            &crate::scene::render_graph::InstanceContext,
        ),
    ) {
        let ViewSpec {
            block: layout_block,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen,
            style_viewport: viewport,
            ..
        } = *view;
        let FillWalk { targets, plot_only, .. } = walk;
        // With no hatch in any block definition there are none, and the walk
        // of every object in the space would find nothing.
        if !crate::scene::render_graph::any_block_definition_holds(document, |entity| {
            matches!(entity, EntityType::Hatch(_))
        }) {
            return;
        }
        let depth_map = self.draw_depth_map();
        let visibility_reveal = if plot_only {
            rustc_hash::FxHashSet::default()
        } else {
            self.visibility_reveal_handles()
        };
        // Plot passes draw the stored drawing; live renders of the walked
        // space hide layers outside its visible set (foreign viewports
        // resolve to `None` inside `render_space_layer_walk`).
        let layer_walk = (!plot_only)
            .then(|| self.render_space_layer_walk(layout_block, viewport))
            .flatten();
        let graph = crate::scene::render_graph::RenderSceneGraph::new(
            document,
            frozen,
            annotation_scale_handle,
            all_visible,
            depth_map.as_ref(),
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&visibility_reveal)
        .with_revealed((!plot_only).then_some(&self.session.visibility.revealed))
        .with_layer_walk(layer_walk)
        .with_annotation_scale(self.display_settings.annotation_scale)
        .with_viewport(viewport);
        let mut hatch_block_memo = std::collections::HashMap::new();
        graph.walk_root_filtered(
            self.render_scene_root(layout_block),
            targets,
            |entity, context| {
                if plot_only && !self.layer_plottable_in_context(entity, context) {
                    return false;
                }

                if context.is_instanced() {
                    return crate::scene::render_graph::member_leads_to_kind(
                        document,
                        entity,
                        &mut hatch_block_memo,
                        &|entity| matches!(entity, EntityType::Hatch(_)),
                    );
                }
                if self.fill_walk_skips(entity.common().handle, &walk) {
                    return false;
                }
                if targets.is_some() {
                    return matches!(entity, EntityType::Insert(_));
                }
                placement_holds_hatch(document, entity, &mut hatch_block_memo)
            },
            |entity, context| {
                if !context.is_instanced() {
                    return;
                }
                let EntityType::Hatch(source_hatch) = entity else {
                    return;
                };
                if plot_only && !self.layer_plottable_in_context(entity, context) {
                    return;
                }
                leaf(entity, source_hatch, context);
            },
        );
    }

    /// Whether a fill walk leaves out the object `handle` of the space, and
    /// the fills it places.
    fn fill_walk_skips(&self, handle: Handle, walk: &FillWalk) -> bool {
        let &FillWalk { include_preview_hidden, plot_only, .. } = walk;
        // REFEDIT draws the working hatches separately. Hide only
        // the checked-out INSERT, including its nested fills.
        if !plot_only && self.session.visibility.refedit_hidden == Some(handle) {
            return true;
        }
        (self.session.visibility.object_isolation.hides(handle)
            && (plot_only || !self.session.is_revealed(handle)))
            || (!include_preview_hidden && self.previews.preview_hidden.contains(&handle))
            || self.parametrics.hidden_dynamic_dimensions.contains(&handle)
            // A dynamic dimension never plots.
            || (plot_only && self.is_dynamic_dimension(handle))
    }

    /// The fading a fill placed by a reference has on screen.
    fn dress_placed_fill(
        &self,
        document: &Document,
        model: &mut HatchModel,
        context: &crate::scene::render_graph::InstanceContext,
        hatch_bg: [f32; 4],
    ) {
        // On screen, a fill on a locked layer, or placed by a reference
        // on one at any depth, fades as the lines of that reference do.
        let locked = |layer: &str| crate::scene::view::render::layer_locked_by_name(document, layer);
        if model.effective_layer.as_deref().is_some_and(locked)
            || context.insert_path.iter().any(|insert| locked(&insert.common.layer))
        {
            self.fade_locked_fill(model, None, hatch_bg);
        }
        // A fill inside a referenced drawing fades by XDWGFADECTL, as
        // the reference's lines do (#4793).
        let in_xref = context.insert_path.iter().any(|insert| {
            document
                .block_records
                .get(&insert.block_name)
                .is_some_and(|record| record.flags.is_xref || record.flags.is_xref_overlay)
        });
        if in_xref {
            use crate::scene::cache::block_cache::xref_fade;
            let options = self.display_settings.display_options;
            model.color = xref_fade(model.color, hatch_bg, options);
            if let crate::scene::model::hatch_model::HatchPattern::Gradient { color2, .. } =
                &mut model.pattern
            {
                *color2 = xref_fade(*color2, hatch_bg, options);
            }
        }
    }
}

/// Whether the blocks `entity` places lead to a hatch; an object that places
/// none counts, as the walk reaches it itself.
fn placement_holds_hatch(
    document: &Document,
    entity: &EntityType,
    memo: &mut std::collections::HashMap<String, bool>,
) -> bool {
    let block_uses: Vec<_> =
        crate::scene::render_graph::entity_render_block_uses(document, entity, 1.0)
            .into_iter()
            .filter(|block_use| block_use.active)
            .collect();
    if block_uses.is_empty() {
        true
    } else {
        block_uses.into_iter().any(|block_use| {
            crate::scene::render_graph::block_contains_hatch(
                document,
                &block_use.insert.block_name,
                memo,
            )
        })
    }
}

/// Draw the whole fill, both ends of a gradient, in `color`, as opaque as
/// it was.
fn shade_whole_fill(model: &mut HatchModel, mut color: [f32; 4]) {
    color[3] = model.color[3];
    model.color = color;
    if let crate::scene::model::hatch_model::HatchPattern::Gradient {
        color2,
        ..
    } = &mut model.pattern
    {
        *color2 = color;
    }
}

/// What makes two placements of a hatch the same picture: the hatch, the
/// linear part of its placement, its outline and its look.
type PlacedFill = (u64, [u64; 9], Vec<u32>, [u32; 4], u32, u32, u32, u8);

/// The place of a fill drawn through a reference, on the picture it shares
/// with the other placements that look the same.
fn placed_instance(
    source: Handle,
    context: &crate::scene::render_graph::InstanceContext,
    model: &HatchModel,
    sources: &mut rustc_hash::FxHashMap<PlacedFill, u64>,
) -> crate::scene::model::instance_model::RenderInstance {
    let matrix = &context.transform.matrix.m;
    // Two cuts of an upright fill may look the same from above.
    let upright = model
        .fill_plane_boundary
        .iter()
        .filter(|_| !context.turned_clips.is_empty())
        .flat_map(|outline| outline.iter());
    let key = (
        source.value(),
        linear_bits(matrix),
        model
            .boundary
            .iter()
            .chain(upright)
            .flat_map(|point| point.map(f32::to_bits))
            .collect::<Vec<_>>(),
        model.color.map(f32::to_bits),
        model.angle_offset.to_bits(),
        model.scale.to_bits(),
        model.line_weight_px.to_bits(),
        model.aci,
    );
    let source_id = *sources
        .entry(key)
        .or_insert_with(crate::scene::model::instance_model::next_source_id);
    crate::scene::model::instance_model::RenderInstance {
        source_id,
        translation: [matrix[0][3], matrix[1][3], matrix[2][3]],
    }
}
