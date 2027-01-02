//! The hatches, pictures, point clouds and texts of a view.

use super::*;

/// The fills and pictures of a view.
pub(super) struct ViewFills {
    pub(super) hatches: Arc<Vec<HatchModel>>,
    pub(super) wipeouts: Arc<Vec<HatchModel>>,
    pub(super) images: Arc<Vec<ImageModel>>,
}

impl Scene {
    pub(super) fn view_fills(&self, view: &ViewFrame<'_>, wires: &ViewWires) -> ViewFills {
        let inst = view.inst;
        let ViewWires { sheet_split, vp_frozen, .. } = wires;
        // The paper sheet instance renders only the paper layout block's own
        // fills (plus a synthetic white fill for the printable area) — NOT the
        // model-block hatches. Those belong inside the floating content
        // viewports; rendering them on the full-canvas sheet would let them
        // bleed past the viewport borders whenever model coords overlap the
        // paper area. Content viewport model builders are block-filtered too;
        // the scissor only clips their already-correct Model Space set.
        let (hatches, wipeout_hatches, paper_images) = if inst.paper_sheet {
            let (hatches, wipeouts, mut images) =
                // Selection shows as a halo (`selection_hatches`), never in the fills.
                self.paper_sheet_render_models_for_view(false);
            let mut wipeouts = wipeouts;
            if let Some(split) = sheet_split {
                let over = |e: &Option<Handle>| e.is_some_and(|h| split.is_over(h.value()));
                let mut cache = self.caches.paper_sheet_split_cache.borrow_mut();
                wipeouts = cache.wipeouts.part(&wipeouts, split.key, inst.sheet_over, |h| over(&h.entity));
                images = cache.images.part(&images, split.key, inst.sheet_over, |i| over(&i.entity));
            }
            (hatches, wipeouts, Some(images))
        } else {
            let hatches = self.hatch_models_for_viewport(inst.handle, vp_frozen, false);
            view.clock.mark("hatch-models");
            let wipeouts = self.wipeout_models_for_viewport(inst.handle, vp_frozen);
            let wipeouts = self.masks_facing(wipeouts, &inst.camera, inst.handle);
            view.clock.mark("wipeout-models");
            (hatches, wipeouts, None)
        };
        view.clock.mark("hatches");
        let viewport_scale = if inst.paper_sheet {
            1.0
        } else {
            self.session.document
                .get_entity(inst.handle)
                .and_then(|entity| match entity {
                    EntityType::Viewport(viewport) => Some(vp_effective_scale(
                        viewport.custom_scale,
                        viewport.view_height,
                        viewport.height,
                    )),
                    _ => None,
                })
                .unwrap_or(1.0)
        };
        let pattern_scale = (self.paper_space_unit_factor() / viewport_scale.max(1.0e-9)) as f32;
        let styled_wire_fills =
            self.display_styled_wire_fills(&wires.source, wires.source_gen, pattern_scale);
        let mut hatches = self.display_styled_hatches(
            hatches,
            styled_wire_fills.as_ref().filter(|fills| !fills.is_empty()),
            pattern_scale,
        );
        if let Some(split) = sheet_split {
            hatches = self.caches.paper_sheet_split_cache.borrow_mut().hatches.part(
                &hatches,
                split.key,
                inst.sheet_over,
                |h| h.entity.is_some_and(|e| split.is_over(e.value())),
            );
        }
        view.clock.mark("styled-hatches");
        let images = if let Some(images) = paper_images {
            images
        } else {
            self.images_facing(self.images_for_viewport(inst.handle, vp_frozen), &inst.camera, inst.handle)
        };
        let images = self.plan_images_for_view(inst, images);
        view.clock.mark("images");
        ViewFills { hatches, wipeouts: wipeout_hatches, images }
    }

    pub(super) fn view_point_clouds(
        &self,
        view: &ViewFrame<'_>,
        wires: &ViewWires,
    ) -> Arc<crate::scene::model::point_cloud::PointCloudSet> {
        let inst = view.inst;
        let full = inst.screen_rect;
        if inst.sheet_over {
            Arc::default()
        } else {
            let camera = &inst.camera;
            let half_h = f64::from(camera.ortho_size());
            let view_id = Self::cloud_view_id(inst.handle, inst.tile_idx);
            let focus = (full.height > 0.0 && half_h.is_finite() && half_h > 0.0).then(|| {
                crate::scene::model::point_cloud::ViewFocus {
                    view: view_id,
                    center: camera.target.to_array(),
                    right: (camera.rotation * glam::Vec3::X).as_dvec3().to_array(),
                    up: (camera.rotation * glam::Vec3::Y).as_dvec3().to_array(),
                    half: [half_h * f64::from(full.width / full.height), half_h],
                }
            });
            self.point_clouds_for_viewport(
                inst.handle,
                &wires.vp_frozen,
                inst.paper_sheet || inst.render_mode == ViewportRenderMode::Wireframe2D,
                view_id,
                &wires.concealed,
                &wires.look,
                focus,
            )
        }
    }

    /// How the point clouds of a view are lit, how many of their points it
    /// draws and where in the draw order.
    pub(super) fn view_cloud_light(
        &self,
        view: &ViewFrame<'_>,
        navigating: bool,
        point_clouds: &crate::scene::model::point_cloud::PointCloudSet,
        draw_depths: &crate::scene::slot_table::DrawDepthMap,
    ) -> [f32; 12] {
        let ViewFrame { inst, flags, .. } = *view;
        use crate::scene::model::point_cloud::{setting, setting_value};
        let value = |name| setting(name).map_or(0, |s| setting_value(&self.session.document, s)) as f32;
        // Lit only in the shaded styles, as the reference.
        let lighting = if flags.mesh_fill && !flags.hidden_line {
            value("POINTCLOUDLIGHTING")
        } else {
            0.0
        };
        let source = value("POINTCLOUDLIGHTSOURCE");
        // The lights follow the view (measured from the reference in
        // view coordinates: right, up, toward the viewer): the default
        // lighting is a key light from the upper left and a fill light
        // from the lower right, the other source one light from above.
        let view = |x: f32, y: f32, z: f32| {
            (inst.camera.rotation * glam::Vec3::new(x, y, z)).normalize_or(glam::Vec3::Z)
        };
        // Hand-tuned light-direction fixture: the `0.318` component only
        // looks like 1/π, so keep the tuned value verbatim.
        #[allow(clippy::approx_constant)]
        let (first, second) = if source > 0.5 {
            (view(-0.034, 0.987, 0.158), glam::Vec3::ZERO)
        } else {
            (view(-0.512, 0.500, 0.698), view(0.834, -0.451, 0.318))
        };
        // While the view moves, POINTCLOUDRTDENSITY per cent of the points.
        let fraction = if navigating {
            value("POINTCLOUDRTDENSITY") / 100.0
        } else {
            1.0
        };
        // One place in the draw order for all of the view's clouds, that of
        // the last one: among themselves their true depth decides.
        let order = point_clouds
            .entities
            .iter()
            .filter_map(|cloud| draw_depths.get(&cloud.value()))
            .map(|[order, _]| *order)
            .fold(0.0, f32::max)
            + crate::scene::pipeline::mesh_gpu::backdrop_order(
                point_clouds
                    .entities
                    .iter()
                    .all(|cloud| self.session.document.get_entity(*cloud).is_some_and(crate::scene::backdrop::is_backdrop)),
            );
        [
            lighting, source, fraction, 0.0, first.x, first.y, first.z, order, second.x,
            second.y, second.z, 0.0,
        ]
    }

    /// SDF text quads (behind OCS_TEXT_SDF). The glyph quads ride on each
    /// entity's own wire (produced by the tessellator, transformed for
    /// block instances by the block-expand loop), so here we simply gather
    /// them from this viewport's wire set. This covers model text, block-
    /// internal text and the paper sheet's own annotation alike — each set
    /// draws only the text that belongs to it. Cached on the wire content
    /// id so an unchanged wire set is not re-walked every frame.
    pub(super) fn view_text(
        &self,
        view: &ViewFrame<'_>,
        wires: &mut ViewWires,
        draw_depths: &crate::scene::slot_table::DrawDepthMap,
    ) -> Arc<TextSet> {
        let inst = view.inst;
        // The reuse fallback inside the gather is keyed per wire SOURCE — the
        // sheet, a Model tile, a content viewport and the implicit view carry
        // different glyph sets even at the same geometry epoch (#403). Paper
        // sheets must also include their layout block: switching layouts does
        // not change the geometry epoch, and a role-only key reused the prior
        // sheet's glyph coordinates while its wires moved correctly. Nor does
        // splitting the sheet at the viewports: a capture draws it whole, and
        // took the empty text of the pass under them for its own. Tiles
        // share the resident Model set, so they share one key; tiles and the
        // implicit view mix in the current layout block (BEDIT swaps sets
        // without a geometry delta, and a fixed tile key kept drawing the
        // drawing's text inside the block editor, #3685).
        let text_source_key: u64 = if self.is_bounded_model_source(&wires.source) {
            0x8000_0000_0000_0000 | wires.content_id
        } else if inst.tile_idx.is_some() {
            0x1000_0000_0000_0000 | self.current_layout_block_handle().value()
        } else if inst.paper_sheet {
            0x2000_0000_0000_0000
                | u64::from(inst.sheet_over) << 59
                | u64::from(wires.sheet_split.is_some()) << 58
                | self.current_layout_block_handle().value()
        } else if inst.handle == document::Handle::NULL {
            0x4000_0000_0000_0000 | self.current_layout_block_handle().value()
        } else {
            0x3000_0000_0000_0000 | inst.handle.value()
        };
        // Over a shared base, the base's glyphs (shared by every view of it)
        // and the overlay's apart. A view freezing layers draws the base's
        // without those of the objects it hides, as its arena does: one set
        // for every view hiding the same objects.
        match wires.arena_base.as_mut().and_then(|base| Some((base.wires.upgrade()?, base))) {
            Some((base_wires, base)) => {
                base.overlay_text = self.gather_text_verts(
                    &base.overlay,
                    base.overlay_id,
                    0x6000_0000_0000_0000 | (base.overlay_id >> 4),
                    draw_depths,
                );
                match base.hidden.as_deref() {
                    Some(hidden) => {
                        let content = {
                            use std::hash::{Hash, Hasher};
                            let mut hasher = rustc_hash::FxHasher::default();
                            (base.content_id, base.hidden_sig).hash(&mut hasher);
                            hasher.finish()
                        };
                        self.gather_shown_text_verts(
                            &base_wires,
                            content,
                            0x7000_0000_0000_0000 | (base.hidden_sig >> 4),
                            0,
                            Some(hidden),
                            draw_depths,
                        )
                    }
                    None => self.gather_text_verts(&base_wires, base.content_id, 0x5000_0000_0000_0000, draw_depths),
                }
            }
            None => {
                let walk = if view.is_content_viewport() {
                    self.render_space_layer_walk(self.model_space_block_handle(), Some(inst.handle))
                } else {
                    self.render_space_layer_walk(self.current_layout_block_handle(), None)
                };
                let layers = Self::layer_walk_sig(walk)
                    ^ Self::frozen_layers_sig(&wires.vp_frozen).rotate_left(17);
                self.gather_shown_text_verts(
                    &wires.all,
                    wires.content_id,
                    text_source_key,
                    layers,
                    None,
                    draw_depths,
                )
            }
        }
    }
}
