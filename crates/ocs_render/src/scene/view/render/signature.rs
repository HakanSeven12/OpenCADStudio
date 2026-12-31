//! What a frame drew: two frames with one signature are the same picture, so
//! the second one is not drawn.

use super::*;

/// Whether a slot still holds the frame of a view: the frame was drawn with
/// the same signature, and, once the view rests, at the same fraction of a
/// pixel. While the scene navigates, a frame a pan of the sheet slides by a
/// fraction of a pixel is moved by whole pixels instead of being drawn again;
/// the frame the view rests on draws it on its exact spot.
pub(super) fn holds_frame(
    drawn_sig: u64,
    drawn_origin: [u32; 2],
    sig: u64,
    origin: [u32; 2],
    navigating: bool,
) -> bool {
    drawn_sig != u64::MAX && sig == drawn_sig && (navigating || origin == drawn_origin)
}

/// One slot's record of the frame it drew: whether that frame holds for a
/// frame with `sig` at `origin` (see [`holds_frame`]). The signature is
/// always recorded; the origin only of a frame drawn in full, so that a
/// frame kept while the view slides is drawn on its exact spot at rest.
pub(super) fn settle_slot(
    render_sig: &mut u64,
    render_origin: &mut [u32; 2],
    sig: u64,
    origin: [u32; 2],
    navigating: bool,
) -> bool {
    let skip = holds_frame(*render_sig, *render_origin, sig, origin, navigating);
    *render_sig = sig;
    if !skip {
        *render_origin = origin;
    }
    skip
}

/// Whether the outlines drawn around the selected and the hovered objects
/// were built again since the slot uploaded them: `(selected, hovered)`.
pub(super) fn annotation_sources_changed(
    inner: &crate::scene::pipeline::Pipeline,
    vp: &ViewportData,
) -> (bool, bool) {
    outlines_changed(
        [
            &inner.cached_selected_annotation_source,
            &inner.cached_annotation_highlight_source,
        ],
        [
            &vp.selected_annotation_context_wires,
            &vp.annotation_context_wires,
        ],
    )
}

/// [`annotation_sources_changed`] for the outlines a slot `uploaded` and
/// the ones a frame draws `now`: `(selected, hovered)`.
pub(super) fn outlines_changed(
    uploaded: [&Option<Arc<Vec<WireModel>>>; 2],
    now: [&Arc<Vec<WireModel>>; 2],
) -> (bool, bool) {
    let changed = |uploaded: &Option<Arc<Vec<WireModel>>>, now: &Arc<Vec<WireModel>>| {
        uploaded.as_ref().map_or(!now.is_empty(), |uploaded| {
            !(uploaded.is_empty() && now.is_empty()) && !Arc::ptr_eq(uploaded, now)
        })
    };
    (changed(uploaded[0], now[0]), changed(uploaded[1], now[1]))
}

/// Hash of everything that determines one viewport's rendered scene image.
/// Two consecutive frames with the same signature are pixel-identical, so the
/// second may skip the geometry passes and re-blit the resolve texture (see the
/// scene-render cache in `Primitive::prepare` / `Pipeline::render`); at rest
/// the frame must also have been drawn at the same fraction of a pixel
/// ([`holds_frame`]). Navigating alone changes nothing in it.
///
/// Deliberately EXCLUDES `hover_region` — the ViewCube highlight renders in its
/// own always-on pass, so cube hover must not force a full scene re-render. Most
/// live previews remain in the signature; simple unclipped wires use a separate
/// surface overlay and do not dirty the cached resident scene.
pub(super) fn render_signature(
    vp: &ViewportData,
    placement: &PhysicalViewport,
    direct_wire_preview: bool,
    hover_changes_base: bool,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    // Camera + per-view shading flags all live in the uniforms (view_rot, eye
    // high/low, viewport size, lineweight, flat_shade, transparency) — hashing
    // the raw POD bytes captures every pan / zoom / orbit / twist and toggle in
    // one shot. Identical camera state recomputes to identical bits, so a still
    // view never spuriously misses the cache.
    bytemuck::bytes_of(&vp.uniforms).hash(&mut h);
    vp.background_image
        .as_ref()
        .map(|image| std::sync::Arc::as_ptr(&image.pixels) as usize)
        .unwrap_or(0)
        .hash(&mut h);
    vp.environment_image
        .as_ref()
        .map(|image| std::sync::Arc::as_ptr(&image.pixels) as usize)
        .unwrap_or(0)
        .hash(&mut h);
    if vp.meshes.is_empty() {
        0usize
    } else {
        std::sync::Arc::as_ptr(&vp.meshes) as usize
    }
    .hash(&mut h);
    if vp.point_clouds.clouds.is_empty() {
        std::ptr::null()
    } else {
        std::sync::Arc::as_ptr(&vp.point_clouds)
    }
    .hash(&mut h);
    // The rasters drawn in the view. A zoom step has one drawn again with
    // no change of geometry (`Scene::apply_reseed`), so the epoch below
    // does not tell it: each raster is told by its pixel buffer.
    if let Some(map) = &vp.live_map {
        map.hash_into(&mut h);
    }
    vp.images.len().hash(&mut h);
    for image in vp.images.iter() {
        (std::sync::Arc::as_ptr(&image.pixels) as usize).hash(&mut h);
    }
    // The lights and the drawn share of the points (fewer while the scene
    // navigates) reach the point cloud pass alone: a view without point
    // clouds keeps its frame when navigation starts or stops.
    if !vp.point_clouds.clouds.is_empty() || !crate::scene::nav_keeps_frame() {
        vp.point_cloud_light.map(f32::to_bits).hash(&mut h);
        for plane in &vp.point_cloud_clip {
            plane.map(f64::to_bits).hash(&mut h);
        }
    }
    vp.frame_epoch.hash(&mut h);
    vp.selection_generation.hash(&mut h);
    vp.separate_wire_highlights.hash(&mut h);
    hover_changes_base.hash(&mut h);
    if hover_changes_base {
        vp.hover_generation.hash(&mut h);
    }
    vp.selected_sig.hash(&mut h);
    vp.wire_content_id.hash(&mut h);
    vp.points.content_gen().hash(&mut h);
    // Over the shared base the view draws the base and its overlay, not its
    // own set: a base or overlay recoloured anew (another plot style, or the
    // style cache rebuilt) draws the view again even when its own set, left
    // unstyled, is the same.
    vp.arena_base
        .as_ref()
        .map(|base| (base.content_id, base.overlay_id, base.motion_preview.as_ref().map(|plan| plan.id)))
        .hash(&mut h);
    vp.fill_mode.hash(&mut h);
    vp.view_wireframe.hash(&mut h);
    vp.show_2d_solid_fills.hash(&mut h);
    vp.draw_order_share.map(f32::to_bits).hash(&mut h);
    vp.mesh_fill.hash(&mut h);
    vp.show_3d_edges.hash(&mut h);
    vp.display_silhouette.hash(&mut h);
    vp.hidden_line.hash(&mut h);
    vp.occluded_edges.hash(&mut h);
    // ViewCube visibility is excluded from the *scene* signature elsewhere only
    // for the live-hover pass; here it MUST invalidate the cache so toggling the
    // cube (NAVVCUBE) re-renders and actually clears the last cube frame
    // instead of leaving its stale pixels on the cached surface.
    vp.show_viewcube.hash(&mut h);
    // Interaction-LOD hatch suppression: differs the signature so the settle
    // frame (skip_hatch flips false) re-renders with hatches and re-caches.
    vp.skip_hatch.hash(&mut h);
    vp.skip_background.hash(&mut h);
    vp.points_alone.hash(&mut h);
    placement.size.width.hash(&mut h);
    placement.size.height.hash(&mut h);
    // The fraction of a pixel the frame is placed at is not part of it:
    // `holds_frame` compares it once the view rests. Panning a sheet moves
    // each viewport's frame by a fraction of a pixel as well; while the view
    // moves, that fraction alone does not draw the viewports again, and the
    // frame the view rests on draws them on their exact spot.
    if !crate::scene::nav_keeps_frame() {
        vp.navigating.hash(&mut h);
    }
    placement.raster.width.to_bits().hash(&mut h);
    placement.raster.height.to_bits().hash(&mut h);
    // Live overlay (command preview / interim / grip drag). Small — a handful
    // of wires — so hashing its coordinates is cheap and catches the endpoint
    // moving with the cursor as well as the preview appearing / clearing.
    if !direct_wire_preview && !vp.preview_wires.is_empty() {
        hash_preview_wires(&vp.preview_wires, &mut h);
    }
    hash_preview_hatches(&vp.preview_hatches, &mut h);
    // Grip-drag / command-preview glyph quads (issue #316). A pure-text slide
    // leaves `preview_wires` empty and moves ONLY these, so a signature that
    // ignored them would let the scene-render cache freeze the dragged text at
    // its first frame (re-blitting a stale texture) until release. Small — one
    // dragged entity — so hashing every vertex is cheap. Hash the high AND low
    // halves of the double-single position: a sub-unit slide at UTM scale shifts
    // only the low residual, so hashing the high f32 alone would miss it.
    // Drawn by the direct overlay pass: not part of the cached base scene.
    if !direct_wire_preview {
        vp.preview_text_verts.len().hash(&mut h);
        for v in vp.preview_text_verts.iter() {
            v.pos[0].to_bits().hash(&mut h);
            v.pos[1].to_bits().hash(&mut h);
            v.pos_low[0].to_bits().hash(&mut h);
            v.pos_low[1].to_bits().hash(&mut h);
        }
    }
    h.finish()
}

/// Live hatch preview. Pattern-origin grip drags keep the boundary fixed and
/// move only the family anchors, so hash both geometry and pattern data.
fn hash_preview_hatches(hatches: &[HatchModel], h: &mut impl std::hash::Hasher) {
    use std::hash::Hash;
    hatches.len().hash(h);
    for model in hatches {
        model.world_origin[0].to_bits().hash(h);
        model.world_origin[1].to_bits().hash(h);
        model.boundary.len().hash(h);
        for point in model.boundary.iter() {
            point[0].to_bits().hash(h);
            point[1].to_bits().hash(h);
        }
        for component in model.color {
            component.to_bits().hash(h);
        }
        model.angle_offset.to_bits().hash(h);
        model.scale.to_bits().hash(h);
        match &model.pattern {
            crate::scene::model::hatch_model::HatchPattern::Solid => {
                0_u8.hash(h);
            }
            crate::scene::model::hatch_model::HatchPattern::Pattern(families) => {
                1_u8.hash(h);
                families.len().hash(h);
                for family in families {
                    family.angle_deg.to_bits().hash(h);
                    family.x0.to_bits().hash(h);
                    family.y0.to_bits().hash(h);
                    family.dx.to_bits().hash(h);
                    family.dy.to_bits().hash(h);
                    for dash in &family.dashes {
                        dash.to_bits().hash(h);
                    }
                }
            }
            crate::scene::model::hatch_model::HatchPattern::Gradient {
                angle_deg,
                color2,
                kind,
                invert,
                shift,
                ..
            } => {
                2_u8.hash(h);
                angle_deg.to_bits().hash(h);
                for component in color2 {
                    component.to_bits().hash(h);
                }
                kind.shader_kind().hash(h);
                invert.hash(h);
                shift.to_bits().hash(h);
            }
        }
    }
}

/// What a shared overlay part draws (`Scene::overlay_order`): what
/// [`hash_preview_wires`] tells apart, and what the overlay pass reads besides.
pub(super) fn hash_overlay_part(wires: &[WireModel], h: &mut impl std::hash::Hasher) {
    use crate::par::prelude::*;
    use std::hash::{Hash, Hasher};
    // Each wire on its own, on all cores: the walks along a large site hold
    // hundreds of megabytes.
    let of_wire = |wire: &WireModel| {
        let mut h = rustc_hash::FxHasher::default();
        hash_preview_wires(std::slice::from_ref(wire), &mut h);
        wire.aci.hash(&mut h);
        wire.aabb.map(f32::to_bits).hash(&mut h);
        wire.selected.hash(&mut h);
        wire.snap_only.hash(&mut h);
        wire.plot_visible.hash(&mut h);
        wire.effective_layer().hash(&mut h);
        wire.block_member().hash(&mut h);
        wire.follows_scale().hash(&mut h);
        h.finish()
    };
    wires.par_iter().map(of_wire).collect::<Vec<u64>>().hash(h);
}

/// The overlay Vec is rebuilt by build_primitive even on unrelated UI events.
/// Hash rendered content, never its allocation address. Include low residuals
/// (UTM-scale motion), style and analytical curves as well as high coordinates.
pub(super) fn hash_preview_wires(wires: &[WireModel], h: &mut impl std::hash::Hasher) {
    use crate::scene::model::wire_model::TangentGeom;
    use std::hash::Hash;
    wires.len().hash(h);
    for w in wires {
        w.name.hash(h);
        w.points_low.hash_into(h);
        for data in [w.points.as_slice(), w.fill_tris.as_slice(), w.fill_tris_low.as_slice()] {
            bytemuck::cast_slice::<_, u8>(data).hash(h);
        }
        let pat = w.pattern();
        for data in [
            &w.taper_widths[..],
            &w.pattern_stations,
            &w.color,
            &pat,
        ] {
            bytemuck::cast_slice::<_, u8>(data).hash(h);
        }
        for value in [w.pattern_length(), w.line_weight_px, w.world_width] {
            value.to_bits().hash(h);
        }
        w.depth_override().map(f32::to_bits).hash(h);
        w.dash_closure.hash(h);
        w.plinegen.hash(h);
        w.dash_from_start.hash(h);
        w.display_visible.hash(h);
        w.fill_is_3d.hash(h);
        w.fill_is_2d_solid.hash(h);
        w.solid_normal.map(|normal| normal.map(f32::to_bits)).hash(h);
        bytemuck::cast_slice::<_, u8>(&w.text_verts).hash(h);
        w.text_halo().hash(h);
        w.point_marker.is_some().hash(h);
        if let Some(marker) = w.point_marker.as_deref().copied() {
            for v in [marker.origin, marker.normal, marker.axis_x, marker.axis_y] {
                v.to_array().map(f64::to_bits).hash(h);
            }
            marker.viewport_percent.to_bits().hash(h);
        }
        w.tangent_from_points.hash(h);
        w.tangent_geoms.len().hash(h);
        for geometry in &w.tangent_geoms {
            std::mem::discriminant(geometry).hash(h);
            match geometry {
                TangentGeom::Line { p1, p2 } => {
                    p1.map(f32::to_bits).hash(h);
                    p2.map(f32::to_bits).hash(h);
                }
                TangentGeom::Circle { center, radius } => {
                    center.map(f32::to_bits).hash(h);
                    radius.to_bits().hash(h);
                }
                TangentGeom::PlanarCircle {
                    center,
                    axis_x,
                    axis_y,
                    radius,
                } => {
                    for v in [center, axis_x, axis_y] {
                        v.map(f64::to_bits).hash(h);
                    }
                    radius.to_bits().hash(h);
                }
                TangentGeom::Arc {
                    center,
                    axis_x,
                    axis_y,
                    radius,
                    start_angle,
                    end_angle,
                } => {
                    for v in [center, axis_x, axis_y] {
                        v.map(f64::to_bits).hash(h);
                    }
                    for v in [radius, start_angle, end_angle] {
                        v.to_bits().hash(h);
                    }
                }
                TangentGeom::PlanarEllipse {
                    center,
                    major_axis,
                    normal,
                    minor_axis_ratio,
                    start_param,
                    end_param,
                } => {
                    for v in [center, major_axis, normal] {
                        v.map(f64::to_bits).hash(h);
                    }
                    for v in [minor_axis_ratio, start_param, end_param] {
                        v.to_bits().hash(h);
                    }
                }
            }
        }
        w.render_instance.is_some().hash(h);
        if let Some(instance) = w.render_instance.as_deref().copied() {
            instance.source_id.hash(h);
            instance.translation.map(f64::to_bits).hash(h);
        }
        w.stub().is_some().hash(h);
        if let Some(stub) = w.stub() {
            Arc::as_ptr(&stub.prototype).hash(h);
            stub.delta.map(f64::to_bits).hash(h);
            stub.depth_delta.to_bits().hash(h);
            stub.linear.map(|rows| rows.map(|row| row.map(f64::to_bits))).hash(h);
        }
    }
}

#[cfg(any(test, feature = "test-hooks"))]
impl Primitive {
    /// The signature `prepare` takes of each viewport's frame when the
    /// canvas is `bounds` in a window of its own size at scale 1, with no
    /// preview drawn over the scene and nothing hovered.
    #[cfg(test)]
    pub(in crate::scene) fn frame_signatures(&self, bounds: Rectangle) -> Vec<u64> {
        let window = Size::new(bounds.width.ceil() as u32, bounds.height.ceil() as u32);
        self.viewports
            .iter()
            .map(|vp| {
                let placement = physical_viewport(
                    Rectangle {
                        x: bounds.x + vp.screen_rect.x * bounds.width,
                        y: bounds.y + vp.screen_rect.y * bounds.height,
                        width: vp.screen_rect.width * bounds.width,
                        height: vp.screen_rect.height * bounds.height,
                    },
                    window,
                );
                render_signature(vp, &placement, false, !vp.separate_wire_highlights)
            })
            .collect()
    }

    /// Whether the scene navigates, as each viewport is told.
    #[cfg(test)]
    pub(in crate::scene) fn frame_navigating(&self) -> Vec<bool> {
        self.viewports.iter().map(|vp| vp.navigating).collect()
    }

    /// The fraction of a pixel each viewport's frame is drawn at, for the
    /// same canvas as [`Self::frame_signatures`].
    #[cfg(test)]
    pub(in crate::scene) fn frame_origins(&self, bounds: Rectangle) -> Vec<[u32; 2]> {
        let window = Size::new(bounds.width.ceil() as u32, bounds.height.ceil() as u32);
        self.viewports
            .iter()
            .map(|vp| {
                physical_viewport(
                    Rectangle {
                        x: bounds.x + vp.screen_rect.x * bounds.width,
                        y: bounds.y + vp.screen_rect.y * bounds.height,
                        width: vp.screen_rect.width * bounds.width,
                        height: vp.screen_rect.height * bounds.height,
                    },
                    window,
                )
                .origin_bits()
            })
            .collect()
    }
}
