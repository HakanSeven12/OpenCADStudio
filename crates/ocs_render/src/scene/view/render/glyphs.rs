//! The glyphs of a view and the highlight of its annotation.

use super::*;

/// What the annotation highlight of a view depends on.
struct AnnotationView<'a> {
    inst: &'a ViewportInstance,
    content_viewport: bool,
    target_block: Handle,
    scale_handle: Option<Handle>,
    scale: f32,
    frozen_layers: &'a [Handle],
    bg: [f32; 4],
    all_visible: bool,
    /// The step the outlines of solids are built for.
    outline_step: Option<i32>,
}

/// The highlight of a view while it is built.
struct AnnotationHighlight<'m> {
    meshes_by_handle: rustc_hash::FxHashMap<Handle, Vec<&'m crate::scene::model::mesh_model::MeshLodSet>>,
    wires: Vec<WireModel>,
    /// The other scale representations of the selected objects.
    alternates: Vec<WireModel>,
    edge_prototypes: EdgePrototypes,
    outline_detail: OutlineDetail,
}

impl Scene {
    /// Gather the SDF glyph quads carried on a viewport's wire set into one
    /// flat vertex list for the text render pass. The tessellator attaches the
    /// quads to each entity's own wire (and the block-expand loop transforms
    /// block-instance quads to world), so gathering is a cheap walk. Cached on
    /// `wire_content_id` — the wire-buffer content id — so an unchanged wire
    /// set (pan / zoom) is walked once, not every frame; the id changes when
    /// geometry or selection rebuilds the wires, re-tinting selected glyphs.
    /// Empty when SDF text is disabled.
    pub(in crate::scene) fn gather_text_verts(
        &self,
        wires: &[WireModel],
        wire_content_id: u64,
        source_key: u64,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) -> std::sync::Arc<TextSet> {
        self.gather_shown_text_verts(wires, wire_content_id, source_key, 0, None, depth_map)
    }

    /// The text sets a frame gathers: the shared base's, those of the views
    /// freezing layers and each view's overlay, kept for every viewport of the
    /// frame. Emptied midway, a view gathered its set again, and the copy was
    /// uploaded apart from the one the views before it share.
    fn text_cache_limit(&self) -> usize {
        (2 * self.frame_wire_set_count() + 2).max(8)
    }

    /// [`Self::gather_text_verts`] without the glyphs of the `hidden`
    /// objects (keyed apart by the caller). `layers` is the signature of what
    /// hides layers in the view: that takes wires out of the set without
    /// changing any text, so glyphs gathered under another one do not hold.
    pub(in crate::scene) fn gather_shown_text_verts(
        &self,
        wires: &[WireModel],
        wire_content_id: u64,
        source_key: u64,
        layers: u64,
        hidden: Option<&rustc_hash::FxHashSet<Handle>>,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) -> std::sync::Arc<TextSet> {
        use std::sync::Arc;
        let limit = self.text_cache_limit();
        // The glyphs bake draw depths: with every depth assigned anew
        // (HATCHTOBACK) the same wires draw other glyphs.
        let depths = self.draw_depth_generation();
        let look = (depths, layers);
        let wire_content_id = wire_content_id ^ depths.rotate_left(40);
        let remember_content = |vertices: &Arc<TextSet>| {
            let mut cache = self.memos.sdf_text_cache.borrow_mut();
            // Both newly gathered and reused vertices create a content key.
            if cache.len() >= limit {
                cache.clear();
            }
            cache.insert(wire_content_id, Arc::clone(vertices));
        };
        {
            let cache = self.memos.sdf_text_cache.borrow();
            if let Some(verts) = cache.get(&wire_content_id) {
                return verts.clone();
            }
        }
        // A new content id (every geometry edit) misses the cache — but if no
        // text-bearing entity changed since the last build, the glyphs are
        // identical, so reuse them instead of re-walking every wire. Reuse is
        // per `source_key`: another source's glyphs are a different wire set,
        // not an older build of this one (#403). The glyphs also bake the
        // entity draw-order depth (below), which shifts whenever an entity is
        // added or removed — reuse only across rank-stable (all-Modified)
        // edits.
        {
            let reuse = {
                let last = self.tessellation.last_sdf_text.borrow();
                match last.get(&source_key) {
                    Some((epoch, held_look, arc))
                        if *held_look == look
                            && self.text_unchanged(*epoch)
                            && self.draw_ranks_stable(*epoch) =>
                    {
                        Some(arc.clone())
                    }
                    _ => None,
                }
            };
            if let Some(arc) = reuse {
                remember_content(&arc);
                self.tessellation
                    .last_sdf_text
                    .borrow_mut()
                    .insert(source_key, (self.epochs.geometry_epoch, look, arc.clone()));
                return arc;
            }
        }
        // Only the chunks whose wires changed are gathered again. Most wires
        // carry no text, but finding the ones that do touches every wire, so
        // the walk runs across the cores.
        let previous = self.tessellation.last_sdf_text.borrow().get(&source_key).map(|(_, _, set)| Arc::clone(set));
        let verts = TextSet::gather(wires, hidden, depth_map, previous.as_ref());
        remember_content(&verts);
        {
            let mut last = self.tessellation.last_sdf_text.borrow_mut();
            if last.len() > limit {
                last.clear();
            }
            last.insert(
                source_key,
                (self.epochs.geometry_epoch, look, verts.clone()),
            );
        }
        verts
    }

    pub(in crate::scene) fn annotation_context_highlight_wires(
        &self,
        inst: &ViewportInstance,
        selected_part: bool,
    ) -> Arc<Vec<WireModel>> {
        self.annotation_context_highlight_parts(inst, selected_part).0
    }

    /// The annotation highlight of the selected (`selected_part`) or the
    /// hovered objects, and the other scale representations of the selected
    /// annotative objects (SELECTIONANNODISPLAY). Those are drawn as they
    /// are, dimmed by XFADECTL, never into the highlight halo.
    pub(in crate::scene) fn annotation_context_highlight_parts(
        &self,
        inst: &ViewportInstance,
        selected_part: bool,
    ) -> (Arc<Vec<WireModel>>, Arc<Vec<WireModel>>) {
        if self.session.selection_set.selected.is_empty()
            && self.highlights.hover_highlight.is_none()
            && self.highlights.constraint_hover_highlights.is_empty()
            && self.highlights.box_hover_highlights.is_empty()
        {
            return (Arc::new(Vec::new()), Arc::new(Vec::new()));
        }

        let interaction_meshes = self.interaction_meshes_arc();
        let view = self.annotation_view(inst, !interaction_meshes.is_empty());
        let key = self.annotation_key(&view, selected_part);

        if selected_part {
            if let Some((selected, segments, parts, wires, alternates)) =
                self.caches.annotation_selected_cache.borrow().get(&key)
            {
                if selected == &self.session.selection_set.selected
                    && segments == &self.session.selection_set.sub_segments
                    && parts == &self.session.selection_set.sub_parts
                {
                    return (Arc::clone(wires), Arc::clone(alternates));
                }
            }
        } else if let Some(wires) = self.caches.annotation_highlight_cache.borrow().get(&key) {
            return (Arc::clone(wires), Arc::new(Vec::new()));
        }

        let mut highlighted: Vec<(Handle, bool)> = if selected_part {
            self.session.selection_set.selected.iter().copied().map(|handle| (handle, true)).collect()
        } else {
            self.hover_highlight_handles()
                .into_iter()
                .filter(|handle| !self.session.selection_set.selected.contains(handle))
                .map(|handle| (handle, false))
                .collect()
        };
        highlighted.sort_unstable_by_key(|(handle, _)| handle.value());
        // Cache miss: materialize the frozen set the visibility walk needs.
        let frozen: rustc_hash::FxHashSet<Handle> = view.frozen_layers.iter().copied().collect();

        // Avoid rescanning every mesh for every highlighted entity. A large
        // cumulative selection contains mostly non-mesh entities, so index
        // the comparatively small mesh set once for this rebuild.
        let mut meshes_by_handle = rustc_hash::FxHashMap::<Handle, Vec<_>>::default();
        for mesh in interaction_meshes.iter() {
            if let Some(handle) = mesh.entity_handle() {
                meshes_by_handle.entry(handle).or_default().push(mesh.as_ref());
            }
        }
        let mut build = AnnotationHighlight {
            meshes_by_handle,
            wires: Vec::new(),
            alternates: Vec::new(),
            edge_prototypes: rustc_hash::FxHashMap::default(),
            outline_detail: OutlineDetail::new(view.outline_step),
        };
        for (handle, selected) in highlighted {
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            if !self.resident_entity_visible(
                entity,
                view.target_block,
                Some(&frozen),
                view.scale_handle,
                true,
            ) {
                continue;
            }

            self.highlight_object(&view, &mut build, entity, selected);
        }

        let wires = Arc::new(build.wires);
        let alternates = Arc::new(build.alternates);
        if selected_part {
            let mut cache = self.caches.annotation_selected_cache.borrow_mut();
            if cache.len() > 16 {
                cache.clear();
            }
            cache.insert(
                key,
                (
                    self.session.selection_set.selected.clone(),
                    self.session.selection_set.sub_segments.clone(),
                    self.session.selection_set.sub_parts.clone(),
                    Arc::clone(&wires),
                    Arc::clone(&alternates),
                ),
            );
        } else {
            let mut cache = self.caches.annotation_highlight_cache.borrow_mut();
            if cache.len() > 16 {
                cache.clear();
            }
            cache.insert(key, Arc::clone(&wires));
        }
        (wires, alternates)
    }

    fn annotation_view<'a>(&'a self, inst: &'a ViewportInstance, has_solids: bool) -> AnnotationView<'a> {
        let content_viewport =
            !inst.paper_sheet && inst.tile_idx.is_none() && inst.handle != Handle::NULL;
        let target_block = if inst.paper_sheet {
            self.current_layout_block_handle()
        } else {
            self.content_render_block_handle()
        };
        let annotation_scale_handle = if inst.paper_sheet {
            self.session.paper_annotation_scale_handle()
        } else if content_viewport {
            self.viewport_scale_handle(inst.handle)
        } else {
            crate::scene::annotative::scale_handle_by_name(
                &self.session.document,
                &self.session.document.header.current_annotation_scale,
            )
        };
        let annotation_scale = if inst.paper_sheet {
            1.0
        } else if content_viewport {
            // viewport_annotation_multiplier's lookup, reusing the handle
            // resolved above instead of rescanning the scale objects again.
            annotation_scale_handle
                .and_then(|handle| match self.session.document.objects.get(&handle) {
                    Some(document::objects::ObjectType::Scale(scale)) => {
                        Some(scale.inverse_factor() as f32)
                    }
                    _ => None,
                })
                .unwrap_or(self.display_settings.annotation_scale)
        } else {
            self.display_settings.annotation_scale
        };
        // Frozen layers as a borrowed slice: the signature fold below reads
        // it directly; the HashSet is built only after a cache miss.
        let frozen_layers: &[Handle] = if content_viewport {
            match self.session.document.get_entity(inst.handle) {
                Some(EntityType::Viewport(viewport)) => &viewport.frozen_layers,
                _ => &[],
            }
        } else {
            &[]
        };
        let bg = self.current_bg();
        let all_visible = self.annotation_all_visible();
        // The outline of a solid is built for the size its edges show at, so
        // in a drawing that has solids the wires follow the steps of this
        // view's scale. A perspective view shows an edge at more than one
        // size and outlines the solids in full.
        let outline_step = (has_solids
            && inst.camera.projection == crate::scene::view::camera::Projection::Orthographic)
            .then(|| {
                crate::scene::outline_detail::step(
                    (inst.screen_rect.height * 0.5 / inst.camera.ortho_size() * device_scale())
                        as f64,
                )
            })
            .flatten();
        // While the view is being zoomed the outlines stay the ones it had:
        // they are built again once it rests, not at every step it crosses.
        let outline_step = {
            let mut steps = self.tessellation.outline_steps.borrow_mut();
            let view = (inst.handle, inst.tile_idx);
            match (outline_step, steps.get(&view)) {
                (Some(_), Some(kept)) if self.navigating_lod() => *kept,
                _ => {
                    steps.insert(view, outline_step);
                    outline_step
                }
            }
        };
        AnnotationView {
            inst,
            content_viewport,
            target_block,
            scale_handle: annotation_scale_handle,
            scale: annotation_scale,
            frozen_layers,
            bg,
            all_visible,
            outline_step,
        }
    }

    /// What tells one annotation highlight of a view from another.
    fn annotation_key(&self, view: &AnnotationView<'_>, selected_part: bool) -> u64 {
        let mut key = 0xcbf2_9ce4_8422_2325_u64;
        let mut mix =
            |value: u64| key = key.rotate_left(17) ^ value.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        mix(self.epochs.geometry_epoch);
        mix(view.outline_step.map_or(u64::MAX, |step| step as u32 as u64));
        if !selected_part {
            // The hover part is `hovered − selected`: it changes on a rollover
            // or marquee tick (hover_generation) and on a selection change.
            mix(self.session.selection_set.selection_generation);
            mix(self.highlights.hover_generation);
        }
        mix(view.target_block.value());
        mix(view.scale_handle.map_or(0, |handle| handle.value()));
        mix(view.scale.to_bits() as u64);
        mix(u64::from(view.content_viewport));
        mix(u64::from(view.all_visible));
        mix(self.display_settings.selection_anno_display as u64);
        mix(self.display_settings.display_options.refedit as u64);
        mix(self.session.active_viewport.map_or(0, |handle| handle.value()));
        mix(crate::scene::text::sdf_atlas::generation());
        for component in view.bg.into_iter().chain(self.display_settings.selection_color) {
            mix(component.to_bits() as u64);
        }
        // Wrapping-add of a bijective mix per handle: duplicates in the
        // slice add rather than cancel in XOR pairs, and equal-sum handle
        // sets do not collapse. Same slice hashes alike; a duplicate only
        // costs a cache miss.
        let mut frozen_sig = view.frozen_layers.len() as u64;
        for handle in view.frozen_layers {
            let x = (handle.value() ^ (handle.value() >> 32)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            frozen_sig = frozen_sig.wrapping_add(x ^ (x >> 16));
        }
        mix(frozen_sig);
        key
    }

    /// Highlight one object: its picked parts, the edges of its solids, the
    /// outline of a hatch or a 3D face, and its other scales.
    fn highlight_object(
        &self,
        view: &AnnotationView<'_>,
        build: &mut AnnotationHighlight<'_>,
        entity: &EntityType,
        selected: bool,
    ) {
        let handle = entity.common().handle;
        let tint = if selected {
            opaque(self.display_settings.selection_color)
        } else {
            WireModel::hover()
        };
        if let Some(points) = selected
            .then(|| self.picked_segment_points(handle).or_else(|| self.picked_part_points(handle)))
            .flatten()
        {
            // Only vertices picked: they show as marks.
            if !points.is_empty() {
                build.wires.push(WireModel::solid_f64(
                    handle.value().to_string(),
                    points,
                    tint,
                    true,
                ));
            }
            return;
        }
        highlight_solids(build, handle, tint, selected);

        if matches!(entity, EntityType::Hatch(_)) {
            if selected {
                if let Some(mut wire) = self.hatch_outline_wire(handle) {
                    self.take_style(&mut wire, view, entity);
                    wire.color = opaque(self.display_settings.selection_color);
                    wire.selected = true;
                    build.wires.push(wire);
                }
            }
            return;
        }

        // The face pass draws a 3D face: no line of the set the highlight
        // searches carries it, so its visible edges are added here.
        if let EntityType::Face3D(face) = entity {
            let points = face3d_edge_points(face);
            if points.len() >= 2 {
                let mut wire = WireModel::solid_f64_named(
                    crate::display::wire_model::WireName::from_handle(handle),
                    points,
                    tint,
                    selected,
                );
                self.take_style(&mut wire, view, entity);
                build.wires.push(wire);
            }
            return;
        }

        // SELECTIONANNODISPLAY: a selected annotative object shows its
        // other scale representations; a hovered one does not.
        if !selected
            || self.display_settings.selection_anno_display == 0
            || !crate::scene::annotative::is_annotative(&self.session.document, entity)
        {
            return;
        }
        self.show_other_scales(view, build, entity, tint);
    }

    /// Give a highlight wire the dashes, weight and colour index of `entity`.
    fn take_style(&self, wire: &mut WireModel, view: &AnnotationView<'_>, entity: &EntityType) {
        let (_, pattern_length, pattern, line_weight_px, aci) = render_style_for_viewport(
            &self.session.document,
            entity,
            view.content_viewport.then_some(view.inst.handle),
        );
        wire.set_dash_pattern(pattern_length, pattern);
        wire.line_weight_px = line_weight_px;
        wire.aci = aci;
    }

    /// Draw the other scale representations of a selected annotative object.
    fn show_other_scales(
        &self,
        view: &AnnotationView<'_>,
        build: &mut AnnotationHighlight<'_>,
        entity: &EntityType,
        tint: [f32; 4],
    ) {
        let handle = entity.common().handle;
        let empty_selection = rustc_hash::FxHashSet::default();
        let mut scales: Vec<Handle> =
            crate::scene::annotative::object_scale_memberships(&self.session.document, handle)
                .into_iter()
                .map(|(_, scale)| scale)
                .collect();
        scales.sort_unstable_by_key(Handle::value);
        scales.dedup();

        let base_visible = !crate::scene::annotative::annotative_offscale_for(
            &self.session.document,
            entity.common(),
            view.scale_handle,
            view.all_visible,
        );
        let displayed_scale = base_visible
            .then(|| {
                crate::scene::annotative::active_object_context_for_scale(
                    &self.session.document,
                    handle,
                    view.scale_handle,
                )
                .map(|context| context.scale)
            })
            .flatten();
        for scale in scales {
            if displayed_scale == Some(scale) {
                continue;
            }
            let context_scale = match self.session.document.objects.get(&scale) {
                Some(document::objects::ObjectType::Scale(value)) => {
                    value.inverse_factor() as f32
                }
                _ => view.scale,
            };
            let block_cache = self.block_cache_arc_for(Some(scale), true, self.session.active_viewport);
            let mut context_wires = crate::scene::tessellate_entity(
                &self.session.document,
                &empty_selection,
                self.session.active_viewport,
                view.bg,
                context_scale,
                Some(scale),
                entity,
                Some(&block_cache),
                None,
                None,
                view.content_viewport.then_some(1.0),
                self.session.visibility.reference_only.handles(),
                self.display_settings.display_options,
            );
            // Dimmed: the selection colour faded toward the background
            // by XFADECTL, without a highlight or halo of its own.
            let dim = crate::scene::cache::block_cache::refedit_fade(
                tint,
                view.bg,
                self.display_settings.display_options,
            );
            for wire in &mut context_wires {
                wire.color = dim;
                wire.selected = false;
                for vertex in &mut wire.text_verts {
                    vertex.color = [dim[0], dim[1], dim[2], vertex.color[3]];
                }
            }
            build.alternates.extend(context_wires);
        }
    }
}

/// Highlight the edges of the solids of `handle`.
fn highlight_solids(build: &mut AnnotationHighlight<'_>, handle: Handle, tint: [f32; 4], selected: bool) {
    let AnnotationHighlight { meshes_by_handle, wires, edge_prototypes, outline_detail, .. } = build;
    for set in meshes_by_handle.get(&handle).into_iter().flatten() {
        let name = format!("{}{}", crate::scene::pipeline::MESH_EDGE_PREFIX, handle.value());
        let level = outline_detail.step_of(set);
        if let Some(stub) = moved_edge_outline(
            set,
            edge_prototypes,
            outline_detail,
            level,
            &name,
            tint,
            selected,
        ) {
            wires.push(stub);
            continue;
        }
        let (edges, _) = set.outline_edges();
        if edges.len() < 2 {
            continue;
        }
        let points = placed_edge_points(
            &outline_detail.edges(set, level),
            set.instance_transform.as_ref(),
        );
        wires.push(edge_outline(name, points, tint, selected));
    }
}
