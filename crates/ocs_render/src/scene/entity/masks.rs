//! The masks of a space: wipeouts and the text and image frames that hide
//! what is behind them.

use super::*;

/// What the clips of its blocks leave of a mask.
struct CutMask {
    world_origin: [f64; 2],
    /// The outline from above.
    boundary: Vec<[f32; 2]>,
    /// The plane of the mask and the outline in it.
    fill_plane: (model::hatch_model::FillPlane, Vec<[f32; 2]>),
    /// Whether a clip cut the outline in the plane rather than from above:
    /// two such cuts may look the same from above.
    cut_in_plane: bool,
}

impl Scene {
    /// Wipeout fill models — rendered in a separate pass AFTER wires so that
    /// wipeouts correctly mask everything below them in the draw order.
    pub fn wipeout_models(
        &self,
        target_block: Handle,
        frozen: Option<&rustc_hash::FxHashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        viewport: Option<Handle>,
    ) -> Vec<HatchModel> {
        let view = ViewSpec {
            all_visible,
            ..self.view_spec(target_block, None, annotation_scale_handle, frozen, viewport)
        };
        self.wipeout_models_for_block_graph(&view, false)
    }

    pub(in crate::scene) fn wipeout_models_for_block_graph(
        &self,
        view: &ViewSpec,
        plot_only: bool,
    ) -> Vec<HatchModel> {
        let ViewSpec {
            block: target_block,
            bg: bg_color,
            anno_override: _,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen,
            style_viewport: viewport,
        } = *view;
        let attached = self.attached_masks(view, plot_only);
        // Without a single mask in the drawing there is nothing to place;
        // skip the walk of every object in the space.
        if !self
            .session.document
            .entities()
            .any(|entity| matches!(entity, EntityType::Wipeout(_)))
        {
            return attached;
        }
        let depth_map = self.draw_depth_map();
        let visibility_reveal = if plot_only {
            rustc_hash::FxHashSet::default()
        } else {
            self.visibility_reveal_handles()
        };
        // LAYWALK hides block-tree wipeouts only in the walked space itself.
        let layer_walk = (!plot_only)
            .then(|| self.render_space_layer_walk(target_block, viewport))
            .flatten();
        let graph = crate::scene::render_graph::RenderSceneGraph::new(
            &self.session.document,
            frozen,
            annotation_scale_handle,
            all_visible,
            depth_map.as_ref(),
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&visibility_reveal)
        .with_revealed((!plot_only).then_some(&self.session.visibility.revealed))
        .with_layer_walk(layer_walk)
        .with_annotation_scale(self.display_settings.annotation_scale);
        let mut models = attached;
        let mut wipeout_sources = rustc_hash::FxHashMap::default();
        let mut wipeout_block_memo = std::collections::HashMap::new();
        graph.walk_root(
            self.render_scene_root(target_block),
            |entity, context| {
                let common = entity.common();
                if plot_only && !self.layer_plottable_in_context(entity, context) {
                    return false;
                }
                if context.is_instanced() {
                    return crate::scene::render_graph::member_leads_to_kind(
                        &self.session.document,
                        entity,
                        &mut wipeout_block_memo,
                        &|entity| matches!(entity, EntityType::Wipeout(_)),
                    );
                }
                if self.entity_temporarily_hidden(common.handle)
                    || (plot_only
                        && self
                            .session
                            .visibility
                            .object_isolation
                            .hides(common.handle))
                {
                    return false;
                }
                // Skip the placements of blocks that hold no mask, as the
                // hatch walk does: they are most of a large drawing.
                self.placement_holds_mask(entity, &mut wipeout_block_memo)
            },
            |entity, context| {
                let EntityType::Wipeout(source) = entity else {
                    return;
                };
                // Show image, Show clipped and Background transparency: the
                // mask hides what is behind only when shown, clipped and opaque.
                if !crate::entities::raster_image::wipeout_masks(source) {
                    return;
                }
                let mut wipeout = source.clone();
                if context.is_instanced() {
                    wipeout.insertion_point = context.transform.apply(source.insertion_point);
                    wipeout.u_vector = context.transform.apply_rotation(source.u_vector);
                    wipeout.v_vector = context.transform.apply_rotation(source.v_vector);
                }
                let Some(CutMask { world_origin, boundary, fill_plane, cut_in_plane }) =
                    Self::cut_mask(&wipeout, context)
                else {
                    return;
                };
                // A selected mask keeps its look; the halo shows the
                // selection (`selected_hatch_overlay_models`).
                let color = bg_color;
                let render_instance = if context.is_instanced() {
                    let matrix = &context.transform.matrix.m;
                    let upright = fill_plane.1.iter().filter(|_| cut_in_plane);
                    let key = (
                        source.common.handle.value(),
                        linear_bits(matrix),
                        boundary
                            .iter()
                            .chain(upright)
                            .flat_map(|point| point.map(f32::to_bits))
                            .collect::<Vec<_>>(),
                        color.map(f32::to_bits),
                    );
                    let source_id = *wipeout_sources
                        .entry(key)
                        .or_insert_with(crate::scene::model::instance_model::next_source_id);
                    Some(crate::scene::model::instance_model::RenderInstance {
                        source_id,
                        translation: [matrix[0][3], matrix[1][3], matrix[2][3]],
                    })
                } else {
                    None
                };
                models.push(HatchModel {
                    // The object a pick or selection names: the reference
                    // drawing it, for a mask inside a block.
                    entity: Some(if context.is_instanced() {
                        context.root_handle
                    } else {
                        source.common.handle
                    }),
                    effective_layer: Some(std::sync::Arc::from(
                        context.effective_layer(&source.common.layer),
                    )),
                    render_instance,
                    draw_depth: context.draw_depth(source.common.handle, depth_map.as_ref()),
                    ..Self::mask_model(world_origin, boundary, fill_plane, color)
                });
            },
        );
        models
    }

    /// Whether the blocks `entity` places lead to a mask; an object that
    /// places none counts, as the walk reaches it itself.
    fn placement_holds_mask(
        &self,
        entity: &EntityType,
        memo: &mut std::collections::HashMap<String, bool>,
    ) -> bool {
        let block_uses: Vec<_> =
            crate::scene::render_graph::entity_render_block_uses(&self.session.document, entity, 1.0)
                .into_iter()
                .filter(|block_use| block_use.active)
                .collect();
        block_uses.is_empty()
            || block_uses.into_iter().any(|block_use| {
                crate::scene::render_graph::block_contains_wipeout(
                    &self.session.document,
                    &block_use.insert.block_name,
                    memo,
                )
            })
    }

    /// `wipeout`, already where its reference places it, cut by the clips of
    /// the blocks it is in. None when nothing of it is left.
    fn cut_mask(
        wipeout: &document::entities::Wipeout,
        context: &crate::scene::render_graph::InstanceContext,
    ) -> Option<CutMask> {
        let mut fill_plane = Self::wipeout_fill_plane(wipeout)?;
        let (world_origin, mut boundary) = Self::wipeout_boundary_2d(wipeout);
        // One that does not lie level is cut in its own plane: from above it may have
        // no area.
        let [x_axis, y_axis] =
            [fill_plane.0.x_axis, fill_plane.0.y_axis].map(glam::DVec3::from);
        let level = x_axis.cross(y_axis).normalize_or_zero().z.abs() > 1.0 - 1e-9;
        let from_above = if level { context.clips.as_slice() } else { &[] };
        for clip in from_above {
            let clip = clip.holding(pick::xclip::fill_points(&boundary, world_origin, None));
            let outline = clip.outline();
            boundary = pick::xclip::clip_hatch_boundary(&boundary, world_origin, outline);
        }
        if boundary.len() < 3 {
            return None;
        }
        if !from_above.is_empty() {
            fill_plane.1 = Self::wipeout_boundary_at_xy(fill_plane.0, world_origin, &boundary)?;
        }
        let in_plane = &context.clips[from_above.len()..];
        for clip in in_plane.iter().chain(&context.turned_clips) {
            fill_plane.1 = clip.cut_in_plane(&fill_plane.0, &fill_plane.1);
            boundary =
                pick::xclip::outline_from_above(&fill_plane.0, world_origin, &fill_plane.1);
        }
        if boundary.len() < 3 {
            return None;
        }
        let cut_in_plane = !in_plane.is_empty() || !context.turned_clips.is_empty();
        Some(CutMask { world_origin, boundary, fill_plane, cut_in_plane })
    }

    /// A mask of `color` over `boundary`, of no object yet.
    fn mask_model(
        world_origin: [f64; 2],
        boundary: Vec<[f32; 2]>,
        (plane, plane_boundary): (model::hatch_model::FillPlane, Vec<[f32; 2]>),
        color: [f32; 4],
    ) -> HatchModel {
        HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: None,
            render_instance: None,
            boundary: Arc::new(boundary),
            boundary_wcs: None,
            fill_plane: Some(plane),
            fill_plane_boundary: Some(Arc::new(plane_boundary)),
            boundary_exterior: None,
            boundary_sources: None,
            boundary_paths: None,
            style: document::entities::HatchStyleType::Normal,
            pattern: model::hatch_model::HatchPattern::Solid,
            name: "WIPEOUT_FILL".into(),
            color,
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            world_origin,
            draw_depth: 0.0,
        }
    }

    /// The masks plugins show with objects of `target_block` (#5990). Each
    /// lies just under its object: over all that is drawn before the object,
    /// and under the object's own lines and the parts shown with it.
    fn attached_masks(
        &self,
        view: &ViewSpec,
        plot_only: bool,
    ) -> Vec<HatchModel> {
        let ViewSpec {
            block: target_block,
            bg: bg_color,
            anno_override: _,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen,
            style_viewport: viewport,
        } = *view;
        let store = &self.session.visibility.attached_graphics;
        let mut owners: Vec<Handle> = store.masked().map(|(owner, _)| owner).collect();
        if owners.is_empty() {
            return Vec::new();
        }
        // Two plugins can each show one with the same object.
        owners.sort_unstable();
        owners.dedup();
        let document = &self.session.document;
        let depth_map = self.draw_depth_map();
        let layer_walk = (!plot_only)
            .then(|| self.render_space_layer_walk(target_block, viewport))
            .flatten();
        let scale = self.mask_scale(target_block, annotation_scale_handle);
        let mut models = Vec::new();
        for owner in owners {
            let Some(entity) = document.get_entity(owner) else { continue };
            let common = entity.common();
            let layer = document.layers.get(&common.layer);
            let plots = !plot_only
                || layer.is_none_or(|layer| {
                    layer.is_plottable
                        && !crate::scene::render_graph::layer_hides_entity(document, entity, layer)
                });
            if !plots
                || !self.resident_entity_visible_for_walk(
                    entity,
                    target_block,
                    frozen,
                    annotation_scale_handle,
                    all_visible,
                    layer_walk,
                )
            {
                continue;
            }
            let [depth, half] = depth_map.get(&owner.value()).copied().unwrap_or_default();
            for part in store.entities(common, scale) {
                let EntityType::Wipeout(mask) = part else { continue };
                let Some(fill_plane) = Self::wipeout_fill_plane(&mask) else { continue };
                let (world_origin, boundary) = Self::wipeout_boundary_2d(&mask);
                models.push(HatchModel {
                    entity: Some(owner),
                    effective_layer: Some(Arc::from(common.layer.as_str())),
                    draw_depth: depth - half * 0.5,
                    ..Self::mask_model(world_origin, boundary, fill_plane, bg_color)
                });
            }
        }
        models
    }

    /// What a paper unit of a mask measures in a view of `block` at the
    /// annotation scale `scale`, as the lines beside it are drawn
    /// ([`Self::effective_anno`]).
    fn mask_scale(&self, block: Handle, scale: Option<Handle>) -> f64 {
        if self.session.current_layout != "Model" && block == self.current_layout_block_handle() {
            return 1.0;
        }
        match scale.and_then(|handle| self.session.document.objects.get(&handle)) {
            Some(ObjectType::Scale(scale)) => scale.inverse_factor(),
            _ => f64::from(self.display_settings.annotation_scale),
        }
    }

    /// [`Self::mask_scale`] as a cache key; 0 while no mask is in paper units.
    pub(in crate::scene) fn paper_mask_sig(&self, block: Handle, scale: Option<Handle>) -> u64 {
        if self.session.visibility.attached_graphics.masked().any(|(_, paper)| paper) {
            self.mask_scale(block, scale).to_bits() | 1
        } else {
            0
        }
    }

    /// Has every view work its masks out again: a plugin showed or took away
    /// one, which no change of the drawing tells.
    pub fn forget_masks(&mut self) {
        self.caches.wipeout_cache.get_mut().clear();
        self.caches.frozen_wipeout_cache.get_mut().clear();
        self.caches.paper_sheet_render_cache.get_mut().clear();
    }

    /// Compute the 2D (XY) boundary polygon for a Wipeout entity.
    /// Wipeout fill boundary as small f32 offsets from the returned world_origin
    /// (the insertion point, kept in f64).
    pub(in crate::scene) fn wipeout_boundary_2d(
        wo: &document::entities::Wipeout,
    ) -> ([f64; 2], Vec<[f32; 2]>) {
        let origin = [wo.insertion_point.x, wo.insertion_point.y];
        let plane = ocs_geom::space::Plane::from_axes(
            [
                wo.insertion_point.x,
                wo.insertion_point.y,
                wo.insertion_point.z,
            ],
            [wo.u_vector.x, wo.u_vector.y, wo.u_vector.z],
            [wo.v_vector.x, wo.v_vector.y, wo.v_vector.z],
        );
        let boundary = Self::wipeout_local_boundary(wo)
            .into_iter()
            .map(|point| {
                if point[0].is_finite() && point[1].is_finite() {
                    let offset = plane.vector_at(point);
                    [offset[0] as f32, offset[1] as f32]
                } else {
                    [f32::NAN; 2]
                }
            })
            .collect();
        (origin, boundary)
    }

    fn wipeout_local_boundary(wo: &document::entities::Wipeout) -> Vec<[f64; 2]> {
        use document::entities::{WipeoutClipMode, WipeoutClipType};
        let mut outer = vec![
            [0.0, 0.0],
            [wo.size.x, 0.0],
            [wo.size.x, wo.size.y],
            [0.0, wo.size.y],
            [0.0, 0.0],
        ];
        if !wo.clipping_enabled
            || wo.clip_boundary_vertices.len() < 3
            || !matches!(wo.clip_type, WipeoutClipType::Polygonal)
        {
            return outer;
        }
        let mut clip: Vec<[f64; 2]> = wo
            .clip_boundary_vertices
            .iter()
            .map(|point| [point.x + wo.size.x * 0.5, wo.size.y * 0.5 - point.y])
            .collect();
        if clip.last() != clip.first() {
            clip.push(clip[0]);
        }
        if matches!(wo.clip_mode, WipeoutClipMode::Inside) {
            outer.push([f64::NAN; 2]);
            outer.extend(clip);
            outer
        } else {
            clip
        }
    }

    fn wipeout_fill_plane(
        wipeout: &document::entities::Wipeout,
    ) -> Option<(model::hatch_model::FillPlane, Vec<[f32; 2]>)> {
        let origin = [
            wipeout.insertion_point.x,
            wipeout.insertion_point.y,
            wipeout.insertion_point.z,
        ];
        let x_axis = [wipeout.u_vector.x, wipeout.u_vector.y, wipeout.u_vector.z];
        let y_axis = [wipeout.v_vector.x, wipeout.v_vector.y, wipeout.v_vector.z];
        ocs_geom::space::Plane::from_axes(origin, x_axis, y_axis).normal()?;
        let boundary = Self::wipeout_local_boundary(wipeout)
            .into_iter()
            .map(|point| [point[0] as f32, point[1] as f32])
            .collect();
        Some((
            model::hatch_model::FillPlane {
                origin,
                x_axis,
                y_axis,
            },
            boundary,
        ))
    }

    fn wipeout_boundary_at_xy(
        plane: model::hatch_model::FillPlane,
        world_origin: [f64; 2],
        boundary: &[[f32; 2]],
    ) -> Option<Vec<[f32; 2]>> {
        let plane = ocs_geom::space::Plane::from_axes(plane.origin, plane.x_axis, plane.y_axis);
        boundary
            .iter()
            .map(|point| {
                if point[0].is_finite() && point[1].is_finite() {
                    plane
                        .coordinates_at_xy([
                            world_origin[0] + point[0] as f64,
                            world_origin[1] + point[1] as f64,
                        ])
                        .map(|point| [point[0] as f32, point[1] as f32])
                } else {
                    Some([f32::NAN; 2])
                }
            })
            .collect()
    }
}
