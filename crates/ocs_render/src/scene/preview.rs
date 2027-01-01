// Auto-split from scene/mod.rs. Pure text-move; behaviour unchanged.
use super::*;
use crate::scene::model::hatch_model::HatchPattern;

pub(super) mod block_parameter;


/// Preview transforms edit world-space points directly. Resolve cached block
/// copies once when taking the snapshot, then detach their translation-only
/// GPU identities so transformed references cannot be regrouped at old offsets.
fn transform_preview_wires(wires: Vec<WireModel>) -> Vec<WireModel> {
    let mut wires = match crate::scene::model::instance_model::expand_stubs(&wires) {
        std::borrow::Cow::Owned(expanded) => expanded,
        std::borrow::Cow::Borrowed(_) => wires,
    };
    for wire in &mut wires {
        wire.render_instance = None;
    }
    wires
}

impl Scene {
    // ── Preview wire ──────────────────────────────────────────────────────

    pub fn set_preview_wires(&mut self, wires: Vec<WireModel>) {
        // Preview wires are an overlay appended to the cached base wire set in
        // `build_primitive`; they are NOT part of the tessellation cache. So a
        // preview update must NOT bump `geometry_epoch` — that would re-
        // tessellate the whole model on every rubber-band frame. The overlay
        // forces a GPU wire re-upload on its own (the `has_overlay` content-id
        // path), and iced redraws after the message that set the preview.
        self.previews.preview_wires = wires;
    }

    /// A plugin's staged provisional overlays (API v52, stage S09): the
    /// projection of the tab's overlay store, drawn like the tool temporary
    /// graphics but owned by the store — a REGEN, a tool's clears and a
    /// command's rubber band never touch it.
    pub fn set_plugin_overlay_wires(&mut self, wires: Vec<WireModel>) {
        self.previews.plugin_overlays = wires;
    }

    /// Publish all edited hatches as one live fill overlay.
    pub fn set_preview_hatches(&mut self, handles: &[Handle]) {
        let mut models = Vec::new();
        for &handle in handles {
            // Keep the existing direct Hatch/Solid preview path. INSERT has no
            // entry in `self.models.hatches`, so this is a no-op for it and the full
            // block expansion below supplies its fills.
            self.append_preview_hatch(handle, &mut models);
        }
        models.extend(self.preview_insert_hatch_models(handles));
        self.previews.preview_hatches = std::sync::Arc::new(models);
    }

    pub fn set_command_preview_hatches(&mut self, models: Vec<HatchModel>) {
        self.previews.preview_hatches = std::sync::Arc::new(models);
    }

    /// Hit test against the stand-in fills of entities a command preview hides
    /// (a hidden fill is skipped by the normal pick, so its hover would drop).
    pub fn preview_hidden_hatch_hit(
        &self,
        cursor: iced::Point,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        aperture_px: f32,
    ) -> Option<Handle> {
        let stand_ins: rustc_hash::FxHashMap<Handle, HatchModel> = self
            .previews.preview_hatches
            .iter()
            .filter_map(|model| {
                let handle = model.entity?;
                self.previews.command_preview_hidden
                    .contains(&handle)
                    .then(|| (handle, model.clone()))
            })
            .collect();
        if stand_ins.is_empty() {
            return None;
        }
        crate::scene::pick::hit_test::click_hit_hatch(
            cursor,
            &stand_ins,
            crate::scene::pick::hit_test::PaneView { bounds, view_rot, eye },
            aperture_px,
            &self.draw_depth_map(),
            None,
        )
    }

    /// The selected fills, drawn only into the hover / selection halo mask:
    /// the fills themselves keep their colour, and a selection change never
    /// regenerates or uploads the resident hatch list of a large drawing.
    pub(super) fn selected_hatch_overlay_models(&self) -> std::sync::Arc<Vec<HatchModel>> {
        if !self.session.document.header.fill_mode {
            return std::sync::Arc::new(Vec::new());
        }
        let selection_sig = self.selected_hatch_sig();
        // A hovered fill rings like a selected one: its pattern or solid
        // fill joins the halo mask, not its boundary alone.
        let hovered = self.hover_highlight_handles();
        if selection_sig == 0 && hovered.is_empty() {
            return std::sync::Arc::new(Vec::new());
        }
        // The same selection draws other fills on another layout.
        let selection_sig = {
            use std::hash::{Hash, Hasher};
            let mut hasher = rustc_hash::FxHasher::default();
            (selection_sig, self.session.current_layout.as_str()).hash(&mut hasher);
            if !hovered.is_empty() {
                self.highlights.hover_generation.hash(&mut hasher);
            }
            // The halo colours are options of their own.
            for value in [self.display_settings.selection_color, WireModel::hover()] {
                value.map(f32::to_bits).hash(&mut hasher);
            }
            hasher.finish()
        };
        let halo_handles: rustc_hash::FxHashSet<Handle> = self
            .session.selection_set.selected
            .iter()
            .copied()
            .chain(hovered.iter().copied())
            .collect();
        if let Some((epoch, sig, models)) = self.caches.selected_hatch_overlay_cache.borrow().as_ref() {
            if *epoch == self.epochs.geometry_epoch && *sig == selection_sig {
                return std::sync::Arc::clone(models);
            }
        }

        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let depth_map = self.draw_depth_map();
        let target_block = self.content_render_block_handle();
        let annotation_scale = self.displayed_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();
        // The halo takes its colour from the mask: a selected fill rings in
        // the selection colour, a hovered one in the hover colour (#5363).
        let selected_rgb = self.display_settings.selection_color;
        let hover_rgb = WireModel::hover();
        let tint = |model: &mut HatchModel, handle: Handle| {
            let rgb = if self.session.selection_set.selected.contains(&handle) {
                selected_rgb
            } else {
                hover_rgb
            };
            model.color = [rgb[0], rgb[1], rgb[2], model.color[3]];
        };
        // Same visibility and style sync as the resident set, so the tinted
        // copy lands exactly on the fill it covers.
        let mut models: Vec<HatchModel> = halo_handles
            .iter()
            .filter_map(|&handle| Some((handle, self.models.hatches.get(&handle)?)))
            .filter(|&(handle, _)| {
                self.hatch_fill_shown(handle, target_block, None, annotation_scale, all_visible)
            })
            .map(|(handle, model)| {
                let mut model = self.synced_hatch_model(
                    handle,
                    model,
                    annotation_scale,
                    None,
                    self.view_state.bg_color,
                    &depth_map,
                    false,
                )
                .1;
                tint(&mut model, handle);
                model
            })
            .collect();
        let own_ms = crate::perf::elapsed_ms(started);
        let own_models = models.len();
        let selected_inserts: Vec<Handle> = halo_handles
            .iter()
            .copied()
            .filter(|&handle| {
                let Some(document::EntityType::Insert(insert)) = self.session.document.get_entity(handle)
                else {
                    return false;
                };
                let common = &insert.common;
                !self.display_entity_invisible(common)
                    && !self.entity_temporarily_hidden(handle)
                    && !self.layer_hidden(&common.layer)
            })
            .collect();
        let (picked_inserts, hovered_inserts): (Vec<Handle>, Vec<Handle>) = selected_inserts
            .iter()
            .partition(|handle| self.session.selection_set.selected.contains(handle));
        for (inserts, rgb) in [(picked_inserts, selected_rgb), (hovered_inserts, hover_rgb)] {
            models.extend(self.selected_insert_hatch_models(&inserts).into_iter().map(|mut model| {
                model.color = [rgb[0], rgb[1], rgb[2], model.color[3]];
                model
            }));
        }
        // Selected masks: their area into the halo mask, in the highlight
        // colour (the masks themselves stay the background).
        let selected = &halo_handles;
        models.extend(
            self.wipeout_models_arc()
                .iter()
                .filter(|model| model.entity.is_some_and(|handle| selected.contains(&handle)))
                .map(|model| {
                    let mut model = model.clone();
                    model.color[3] = 1.0;
                    if let Some(handle) = model.entity {
                        tint(&mut model, handle);
                    }
                    model
                }),
        );
        let models = std::sync::Arc::new(models);
        let elapsed_ms = crate::perf::elapsed_ms(started);
        if elapsed_ms >= 1.0 {
            crate::perf_record!(
                "[perf] hatch-selection-overlay build={elapsed_ms:.1}ms own={own_ms:.1}ms/{own_models} inserts={} selected={} models={}",
                selected_inserts.len(),
                self.session.selection_set.selected.len(),
                models.len(),
            );
        }
        *self.caches.selected_hatch_overlay_cache.borrow_mut() = Some((
            self.epochs.geometry_epoch,
            selection_sig,
            std::sync::Arc::clone(&models),
        ));
        models
    }

    pub fn set_area_preview_regions(&mut self, regions: &[AreaPreviewRegion]) {
        let mut models = Vec::new();
        for region in regions {
            match &region.source {
                AreaPreviewSource::Handles(handles) => {
                    for &handle in handles {
                        self.append_area_preview_handle(handle, region.subtract, &mut models);
                    }
                }
                AreaPreviewSource::Boundary(boundary) => {
                    if let Some(model) =
                        Self::area_preview_hatch(std::slice::from_ref(boundary), region.subtract)
                    {
                        models.push(model);
                    }
                }
                AreaPreviewSource::Measured { rings, plane } => {
                    models.extend(Self::measured_area_hatch(rings, *plane));
                }
            }
        }
        self.previews.preview_hatches = std::sync::Arc::new(models);
    }

    fn append_area_preview_handle(
        &self,
        handle: Handle,
        subtract: bool,
        models: &mut Vec<HatchModel>,
    ) {
        if let Some(mut model) = self.models.hatches.get(&handle).cloned() {
            Self::style_area_preview_hatch(&mut model, subtract);
            models.push(model);
            return;
        }

        let direct_boundary =
            crate::scene::project::clip_boundary_polygon_for_document(&self.session.document, handle, 0.0);
        let mut rings = if direct_boundary.len() >= 3 {
            vec![direct_boundary
                .into_iter()
                .map(|point| [point[0] as f64, point[1] as f64])
                .collect()]
        } else {
            Vec::new()
        };
        if !rings.is_empty() {
            if let Some(model) = Self::area_preview_hatch(&rings, subtract) {
                models.push(model);
            }
            return;
        }
        for wire in self.wire_models_for(&[handle]) {
            let mut ring = Vec::new();
            for (index, point) in wire.points.iter().enumerate() {
                let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
                let x = point[0] as f64 + low[0] as f64;
                let y = point[1] as f64 + low[1] as f64;
                if x.is_finite() && y.is_finite() {
                    let candidate = [x, y];
                    if ring.last().is_none_or(|last| *last != candidate) {
                        ring.push(candidate);
                    }
                } else {
                    Self::push_area_preview_ring(&mut rings, &mut ring);
                }
            }
            Self::push_area_preview_ring(&mut rings, &mut ring);
        }
        if let Some(model) = Self::area_preview_hatch(&rings, subtract) {
            models.push(model);
        }
    }

    fn push_area_preview_ring(rings: &mut Vec<Vec<[f64; 2]>>, ring: &mut Vec<[f64; 2]>) {
        if ring.len() >= 3 {
            let min_x = ring
                .iter()
                .map(|point| point[0])
                .fold(f64::INFINITY, f64::min);
            let max_x = ring
                .iter()
                .map(|point| point[0])
                .fold(f64::NEG_INFINITY, f64::max);
            let min_y = ring
                .iter()
                .map(|point| point[1])
                .fold(f64::INFINITY, f64::min);
            let max_y = ring
                .iter()
                .map(|point| point[1])
                .fold(f64::NEG_INFINITY, f64::max);
            let diagonal_sq = (max_x - min_x).powi(2) + (max_y - min_y).powi(2);
            let twice_area = ring
                .iter()
                .zip(ring.iter().cycle().skip(1))
                .take(ring.len())
                .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
                .sum::<f64>()
                .abs();
            if twice_area > diagonal_sq * 1e-12 {
                rings.push(std::mem::take(ring));
                return;
            }
        }
        ring.clear();
    }

    fn area_preview_hatch(rings: &[Vec<[f64; 2]>], subtract: bool) -> Option<HatchModel> {
        let origin = rings.iter().find_map(|ring| ring.first()).copied()?;
        let mut boundary = Vec::new();
        let mut first = true;
        for ring in rings.iter().filter(|ring| ring.len() >= 3) {
            if !first {
                boundary.push([f32::NAN, f32::NAN]);
            }
            first = false;
            boundary.extend(
                ring.iter()
                    .map(|point| [(point[0] - origin[0]) as f32, (point[1] - origin[1]) as f32]),
            );
        }
        if boundary.len() < 3 {
            return None;
        }
        let mut model = HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: None,
            render_instance: None,
            world_origin: origin,
            boundary: std::sync::Arc::new(boundary),
            boundary_wcs: None,
            fill_plane: None,
            fill_plane_boundary: None,
            boundary_exterior: None,
            boundary_sources: None,
            boundary_paths: None,
            style: document::entities::HatchStyleType::Normal,
            pattern: HatchPattern::Solid,
            name: "AREA_PREVIEW".into(),
            color: [0.0; 4],
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            // Over the fills of the drawing: a solid one would hide it.
            draw_depth: 1.0,
        };
        Self::style_area_preview_hatch(&mut model, subtract);
        Some(model)
    }

    /// The green fill of a measured area. `rings` are in `plane`: the outline,
    /// then the islands.
    fn measured_area_hatch(
        rings: &[Vec<[f64; 2]>],
        plane: crate::entities::transform::WorkingPlane,
    ) -> Option<HatchModel> {
        let world = |&[x, y]: &[f64; 2]| plane.to_world(glam::DVec3::new(x, y, 0.0));
        let flat: Vec<Vec<[f64; 2]>> = rings
            .iter()
            .map(|ring| {
                ring.iter()
                    .map(|p| world(p).truncate().to_array())
                    .collect()
            })
            .collect();
        let mut model = Self::area_preview_hatch(&flat, false)?;
        // From its first point, so that a place far from the origin costs no
        // precision.
        let anchor = *rings.first()?.first()?;
        let mut outline = Vec::new();
        for ring in rings {
            if !outline.is_empty() {
                outline.push([f32::NAN, f32::NAN]);
            }
            outline.extend(
                ring.iter()
                    .map(|p| [(p[0] - anchor[0]) as f32, (p[1] - anchor[1]) as f32]),
            );
        }
        model.fill_plane = Some(crate::scene::model::hatch_model::FillPlane {
            origin: world(&anchor).to_array(),
            x_axis: plane.x.to_array(),
            y_axis: plane.y.to_array(),
        });
        model.fill_plane_boundary = Some(std::sync::Arc::new(outline));
        model.color = [0.15, 0.80, 0.30, 0.30];
        Some(model)
    }

    fn style_area_preview_hatch(model: &mut HatchModel, subtract: bool) {
        model.pattern = HatchPattern::Solid;
        model.name = "AREA_PREVIEW".into();
        model.color = if subtract {
            [1.0, 0.28, 0.18, 0.16]
        } else {
            [0.15, 0.55, 1.0, 0.12]
        };
        model.aci = 0;
        model.line_weight_px = 1.0;
        model.angle_offset = 0.0;
        model.scale = 1.0;
        model.draw_depth = 1.0;
    }

    fn append_preview_hatch(&self, handle: Handle, models: &mut Vec<HatchModel>) {
        let Some(cached) = self.models.hatches.get(&handle) else {
            return;
        };
        // A fill on the sheet is previewed as the sheet draws it.
        let mut model = self
            .sheet_drawn_hatch_model()(handle, cached)
            .unwrap_or_else(|| cached.clone());
        let Some(entity) = self.session.document.get_entity(handle) else {
            return;
        };

        let style = self.render_style(entity);
        model.aci = style.4;
        model.line_weight_px = style.3;
        if !matches!(
            model.pattern,
            crate::scene::model::hatch_model::HatchPattern::Gradient { .. }
        ) {
            model.color = style.0;
        }
        if self.session.selection_set.selected.contains(&handle) {
            model.color = [0.15, 0.55, 1.00, model.color[3]];
        }
        model.draw_depth = self
            .draw_depth_map()
            .get(&handle.value())
            .map_or(0.0, |depth| depth[0]);

        if let EntityType::Hatch(hatch) = entity {
            models.extend(self.hatch_backdrop(hatch, &model, (style.0, style.4), None));
        }
        models.push(model);
    }

    pub fn set_preview_text(&mut self, verts: Vec<crate::scene::pipeline::text_gpu::TextVertex>) {
        // Overlay glyphs — same reasoning as `set_preview_wires`: no geometry
        // bump. Uploaded to a dedicated per-frame text buffer in `prepare`.
        self.previews.preview_text = verts;
    }

    /// Whether the rubber band and the dynamic-input guide of a running
    /// command or grip drag are drawn. A view being dragged (pan, orbit,
    /// zoom) shows neither: both end at the cursor's last drawing point,
    /// which the drag leaves behind. They return with the first cursor
    /// position after the drag.
    pub fn drawing_feedback_shown(&self) -> bool {
        !self.selection.borrow().input.middle_down
    }

    /// The rubber band a frame draws: the live segment and the preview
    /// wires of the running command, or only what it highlights while the
    /// view is dragged: that lies in the drawing, not at the cursor.
    pub fn shown_rubber_band(&self) -> (Option<&WireModel>, Vec<&WireModel>) {
        if self.drawing_feedback_shown() {
            (self.previews.interim_wire.as_ref(), self.previews.preview_wires.iter().collect())
        } else if self.table_edit.table_cell_editing.is_some() {
            // The table being edited is drawn from these wires (its own
            // lines stand in for the hidden table), not a rubber band: they
            // stay while the view is dragged.
            (None, self.previews.preview_wires.iter().collect())
        } else {
            (None, self.previews.preview_wires.iter().filter(|wire| wire.is_halo()).collect())
        }
    }

    pub fn clear_preview_wire(&mut self) {
        self.set_command_preview_hidden(&[]);
        // No geometry bump — see `set_preview_wires`. Dropping the overlay
        // flips the wire content id back to the base tessellation id, which
        // re-uploads the base wires (without the preview) on the next frame.
        self.previews.preview_wires = vec![];
        self.previews.solid_history_preview_wires.clear();
        if !self.previews.preview_hatches.is_empty() {
            self.previews.preview_hatches = std::sync::Arc::new(Vec::new());
        }
        self.previews.preview_text = vec![];
        self.previews.interim_wire = None;
        // Drop any point-picked window marquee (STRETCH) so it doesn't linger
        // after the command ends before the next mouse move. (#291)
        self.selection.borrow_mut().gesture.preview_box = None;
    }

    pub fn wire_models_for(&self, handles: &[document::Handle]) -> Vec<WireModel> {
        let context = std::cell::OnceCell::new();
        let wires = handles
            .iter()
            .flat_map(|&handle| self.preview_wires_for_entity(&context, handle))
            .collect();
        transform_preview_wires(wires)
    }

    /// Generate each entity's preview with one shared tessellation context
    /// while keeping the owner available for per-entity grip checks.
    pub fn wire_models_with_handles<'a>(
        &'a self,
        handles: &'a [Handle],
    ) -> impl Iterator<Item = (Handle, Vec<WireModel>)> + 'a {
        let context = std::cell::OnceCell::new();
        handles.iter().map(move |&handle| {
            (handle, transform_preview_wires(self.preview_wires_for_entity(&context, handle)))
        })
    }

    pub(super) fn preview_wires_for_entity(
        &self,
        context: &std::cell::OnceCell<TessellationContext>,
        handle: Handle,
    ) -> Vec<WireModel> {
        match self.session.document.get_entity(handle) {
            // An edit preview follows the live hatch boundary updated by grip edits.
            Some(EntityType::Hatch(_)) => self.hatch_outline_wire(handle).into_iter().collect(),
            Some(entity) => self.off_plan_outline(entity).unwrap_or_else(|| self.tessellate_one_in(context, entity)),
            None => Vec::new(),
        }
    }

    /// Current candidate geometry for a hot grip. Solid-history candidates
    /// live outside the document until placement; ordinary entities continue
    /// to use their current tessellation.
    pub fn grip_wire_models_for(&self, handles: &[document::Handle]) -> Vec<WireModel> {
        handles
            .iter()
            .flat_map(|handle| {
                self.previews.solid_history_preview_wires
                    .get(handle)
                    .cloned()
                    .unwrap_or_else(|| self.wire_models_for(std::slice::from_ref(handle)))
            })
            .map(|mut wire| {
                // A hidden frame shows while its object is edited.
                if !wire.snap_only {
                    wire.display_visible = true;
                }
                wire
            })
            .collect()
    }

    /// Split a MIRROR selection into plain ghost wires (reflected wholesale) and
    /// text ghosts paired with their bounding-box centre. Lets the preview match
    /// the commit for TEXT: MIRRTEXT on → true glyph mirror (full reflection, same
    /// as plain geometry); MIRRTEXT off → right-reading at the mirror-symmetric
    /// position (reflect the centre, translate) instead of hugging the axis.
    pub fn mirror_preview_parts(
        &self,
        handles: &[Handle],
    ) -> (Vec<WireModel>, Vec<(WireModel, glam::DVec3)>) {
        let mut plain: Vec<WireModel> = Vec::new();
        let mut texts: Vec<(WireModel, glam::DVec3)> = Vec::new();
        let context = std::cell::OnceCell::new();
        for h in handles {
            let Some(e) = self.session.document.get_entity(*h) else {
                continue;
            };
            if matches!(e, EntityType::Text(_)) {
                let wires = self.tessellate_one_in(&context, e);
                let mut lo = [f64::INFINITY; 2];
                let mut hi = [f64::NEG_INFINITY; 2];
                for w in &wires {
                    for (i, p) in w.points.iter().enumerate() {
                        if !p[0].is_finite() || !p[1].is_finite() {
                            continue;
                        }
                        // Reconstruct f64 world from the double-single pair (the
                        // low residual may be absent on some wires).
                        let l = w.points_low.get(i).unwrap_or([0.0; 3]);
                        let (x, y) = (p[0] as f64 + l[0] as f64, p[1] as f64 + l[1] as f64);
                        lo[0] = lo[0].min(x);
                        lo[1] = lo[1].min(y);
                        hi[0] = hi[0].max(x);
                        hi[1] = hi[1].max(y);
                    }
                }
                let center = if lo[0] <= hi[0] {
                    glam::DVec3::new((lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, 0.0)
                } else {
                    glam::DVec3::ZERO
                };
                for w in wires {
                    texts.push((w, center));
                }
            } else {
                plain.extend(self.tessellate_one_in(&context, e));
            }
        }
        (transform_preview_wires(plain), texts)
    }

    /// Boundary wire for edit previews and selected hatches, as the hatch is
    /// drawn: on the sheet, at the scale the sheet stores.
    pub(super) fn hatch_outline_wire(&self, handle: Handle) -> Option<WireModel> {
        let m = self.models.hatches.get(&handle)?;
        let drawn = self.sheet_drawn_hatch_model()(handle, m);
        Self::hatch_model_outline_wire(handle, drawn.as_ref().unwrap_or(m))
    }

    fn hatch_model_outline_wire(handle: Handle, m: &HatchModel) -> Option<WireModel> {
        let (wx, wy) = (m.world_origin[0], m.world_origin[1]);
        let pts: Vec<[f64; 3]> = m
            .boundary
            .iter()
            .map(|&[x, y]| {
                if x.is_finite() && y.is_finite() {
                    [wx + x as f64, wy + y as f64, 0.0]
                } else {
                    [f64::NAN; 3]
                }
            })
            .collect();
        if pts.len() < 2 {
            return None;
        }
        let mut wire = WireModel::solid_f64(handle.value().to_string(), pts, m.color, false);
        wire.aci = m.aci;
        wire.line_weight_px = m.line_weight_px;
        Some(wire)
    }

    /// Fill-only geometry has no resident wire for the normal rollover halo.
    /// Supply its boundary as a hover halo while an entity-pick command
    /// previews a top-level hatch or an Insert whose visible children contain
    /// hatches.
    pub fn fill_hover_preview_wires(&self, handle: Handle) -> Vec<WireModel> {
        let wires: Vec<WireModel> = match self.session.document.get_entity(handle) {
            Some(EntityType::Hatch(_)) => self.hatch_outline_wire(handle).into_iter().collect(),
            Some(EntityType::Insert(_)) => self
                .insert_hatches_for_click()
                .get(&handle)
                .into_iter()
                .flatten()
                .filter_map(|model| Self::hatch_model_outline_wire(handle, model))
                .collect(),
            _ => Vec::new(),
        };
        wires.into_iter().map(|wire| wire.into_halo(WireModel::hover())).collect()
    }

    /// Highlight a MATCHPROP source while the command gathers its first target.
    pub fn matchprop_source_highlight_wires(&self, handle: Handle) -> Vec<WireModel> {
        let Some(entity) = self.session.document.get_entity(handle).cloned() else {
            return Vec::new();
        };
        let mut wires = self.wires_for_entities(&[entity]);
        // Hatch fills and nested insert fills have no resident outline wire,
        // so include their transient boundary geometry as well.
        wires.extend(self.fill_hover_preview_wires(handle));
        Self::halo_copies(&wires, WireModel::SELECTED)
    }

    /// The hover halo around a MATCHPROP target's property preview.
    pub fn matchprop_target_glow_wires(&self, wires: &[WireModel]) -> Vec<WireModel> {
        Self::halo_copies(wires, WireModel::hover())
    }

    /// Halo copies of `wires` in `color`: the objects keep their own look.
    fn halo_copies(wires: &[WireModel], color: [f32; 4]) -> Vec<WireModel> {
        wires
            .iter()
            .map(|wire| {
                let mut halo = wire.clone().into_halo(color);
                halo.selected = false;
                halo
            })
            .collect()
    }

    /// The fill an edited copy of hatch `handle` would draw, standing in for
    /// the original while an edit is previewed (HATCHEDIT's panel).
    pub fn edited_hatch_preview(&self, handle: Handle, edited: &EntityType) -> Vec<HatchModel> {
        let EntityType::Hatch(dxf) = edited else {
            return Vec::new();
        };
        let color = self.render_style(edited).0;
        Self::hatch_model_from_dxf(dxf, color)
            .map(|mut model| {
                model.entity = Some(handle);
                model
            })
            .into_iter()
            .collect()
    }

    /// Build a non-mutating MATCHPROP target preview using the same property
    /// kernel as the eventual apply, including the fill style for hatches.
    pub fn matchprop_target_preview(
        &self,
        source: Handle,
        target: Handle,
    ) -> Option<(Vec<WireModel>, Vec<HatchModel>)> {
        let source_entity = self.session.document.get_entity(source)?.clone();
        let mut target_entity = self.session.document.get_entity(target)?.clone();
        let opts = crate::entities::match_props::MatchOpts::for_document(&self.session.document);
        crate::entities::match_props::match_properties_kernel(
            &source_entity,
            &mut target_entity,
            &opts,
        );
        if let Some(matched) = crate::entities::match_props::match_annotation_onto_mleader(
            &source_entity,
            &target_entity,
            &self.session.document,
            &opts,
        ) {
            target_entity = matched;
        }
        if let (true, EntityType::MultiLeader(_), EntityType::MultiLeader(target)) = (
            opts.has(crate::entities::match_props::MatchOpts::MLEADER),
            &source_entity,
            &mut target_entity,
        ) {
            crate::entities::multileader_text::settle(target, &self.session.document);
        }

        // The interactive handler also transfers this hatch-specific xdata
        // outside the shared entity kernel. Mirror it on the preview clone so
        // the fill reflects the same background that a click will apply.
        if let (true, EntityType::Hatch(source_hatch), EntityType::Hatch(target_hatch)) = (
            opts.has(crate::entities::match_props::MatchOpts::HATCH),
            &source_entity,
            &mut target_entity,
        ) {
            match crate::entities::hatch::background_color(source_hatch) {
                Some(color) => crate::entities::hatch::set_background_color(target_hatch, &color),
                None => crate::entities::hatch::clear_background_color(target_hatch),
            }
        }
        // A centre line is rebuilt on its own sources, as the click does.
        if let (true, EntityType::Line(line)) = (
            opts.has(crate::entities::match_props::MatchOpts::CENTER),
            &target_entity,
        ) {
            if let Some(rebuilt) = self.centerline_with_extensions_of(&source_entity, line) {
                target_entity = EntityType::Line(rebuilt);
            }
        }

        let mut wires = self.wires_for_entities(std::slice::from_ref(&target_entity));
        for wire in &mut wires {
            wire.selected = false;
        }

        let color = self.render_style(&target_entity).0;
        let hatch = match &target_entity {
            EntityType::Hatch(dxf) => Self::hatch_model_from_dxf(dxf, color),
            EntityType::Solid(solid) => Some(Self::solid_hatch_model(solid, color)),
            _ => None,
        };
        let mut hatches = hatch.into_iter().collect::<Vec<_>>();
        for model in &mut hatches {
            // The stand-in stands for the target: its hover hit-test and its
            // hidden original are found through this handle.
            model.entity = Some(target);
        }
        for model in &hatches {
            if let Some(outline) = Self::hatch_model_outline_wire(target, model) {
                wires.push(outline);
            }
        }
        Some((wires, hatches))
    }

    /// Build wire models for an arbitrary slice of entities (e.g. clipboard contents).
    /// Entities need not be in the document — they are tessellated directly.
    /// Resolve cached block copies before consumers transform or count their
    /// points, just like the handle-based edit preview snapshots.
    pub fn wires_for_entities(&self, entities: &[document::EntityType]) -> Vec<WireModel> {
        let entities: Vec<&EntityType> = entities.iter().collect();
        transform_preview_wires(self.tessellate_all(&entities))
    }

    /// Shows `wires` as temporary graphics (kept across commands; REGEN
    /// clears them).
    pub fn set_temp_graphics(&mut self, wires: Vec<WireModel>) {
        self.previews.temp_graphics = wires;
    }

    /// Leaves the current temporary graphics on the drawing while the tool
    /// draws new ones.
    pub fn keep_temp_graphics(&mut self) {
        let wires = std::mem::take(&mut self.previews.temp_graphics);
        self.previews.kept_temp_graphics.extend(wires);
    }

    /// Clears every temporary graphic, kept ones too.
    pub fn clear_temp_graphics(&mut self) {
        self.previews.temp_graphics.clear();
        self.previews.kept_temp_graphics.clear();
    }

    pub fn set_interim_wire(&mut self, w: WireModel) {
        // Overlay wire — same reasoning as `set_preview_wires`: no geometry
        // bump, so the model isn't re-tessellated on every interim update.
        self.previews.interim_wire = Some(w);
    }

    /// Tessellate one block definition's entities into block-local wire models
    /// (insertion base at origin) for the block-palette thumbnail. Nested INSERTs
    /// expand through the block cache; invisible members (another visibility
    /// state) are left out, as on the canvas. Unknown / empty block → `vec![]`.
    pub fn block_preview_wires(&self, name: &str) -> Vec<WireModel> {
        use document::EntityType;
        let Some(br) = self.session.document.block_records.get(name) else {
            return vec![];
        };
        let shown: Vec<&EntityType> = br
            .entity_handles
            .iter()
            .filter_map(|&handle| self.session.document.get_entity(handle))
            .filter(|e| !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_)) && !e.common().invisible)
            .collect();
        // A REFEDIT thumbnail can be the first consumer of block geometry.
        // Reuse a warm scene cache, but don't build every other xref just to
        // draw the nested references of this one.
        let isolated = (br.flags.is_xref || br.flags.is_xref_overlay)
            && !self.caches.block_defn_cache.borrow().values()
                .any(|(epoch, _)| *epoch == self.epochs.block_epoch);
        transform_preview_wires(self.tessellate_all_with_block(&shown, isolated.then_some(name)))
    }
}

#[derive(Clone)]
pub struct AreaPreviewRegion {
    pub source: AreaPreviewSource,
    pub subtract: bool,
}

#[derive(Clone)]
pub enum AreaPreviewSource {
    Handles(Vec<Handle>),
    Boundary(Vec<[f64; 2]>),
    /// An area measured in `plane`: its outline, then its islands.
    Measured {
        rings: Vec<Vec<[f64; 2]>>,
        plane: crate::entities::transform::WorkingPlane,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::Line;
    use document::types::Vector3;
    use document::EntityType;

    #[test]
    fn a_measured_area_is_filled_around_its_islands_on_its_own_plane() {
        use glam::DVec3;
        let square = |x: f64, y: f64, size: f64| {
            vec![[x, y], [x + size, y], [x + size, y + size], [x, y + size]]
        };
        // Upright, far from the origin.
        let plane = crate::entities::transform::WorkingPlane {
            origin: DVec3::new(500_000.0, 20.0, 0.0),
            x: DVec3::X,
            y: DVec3::Z,
            z: DVec3::NEG_Y,
        };
        let far = 4_000_000.0;
        let mut scene = Scene::new();
        scene.set_area_preview_regions(&[AreaPreviewRegion {
            source: AreaPreviewSource::Measured {
                rings: vec![square(far, 1.0, 10.0), square(far + 2.0, 3.0, 0.25)],
                plane,
            },
            subtract: false,
        }]);
        let [fill] = &scene.previews.preview_hatches[..] else {
            panic!("one fill");
        };
        let placed = fill.fill_plane.expect("a plane");
        assert_eq!(placed.origin, [4_500_000.0, 20.0, 1.0]);
        assert_eq!(
            (placed.x_axis, placed.y_axis),
            ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0])
        );
        let outline = fill.fill_plane_boundary.as_deref().expect("an outline");
        let rings: Vec<_> = outline.split(|point| point[0].is_nan()).collect();
        assert_eq!(
            rings[0],
            [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
        );
        assert_eq!(
            rings[1],
            [[2.0, 2.0], [2.25, 2.0], [2.25, 2.25], [2.0, 2.25]]
        );
        assert_eq!(rings.len(), 2);
    }

    #[test]
    fn block_preview_wires_tessellates_block_entities() {
        let mut s = Scene::new();
        let mut line = Line::new();
        line.start = Vector3::new(0.0, 0.0, 0.0);
        line.end = Vector3::new(10.0, 5.0, 0.0);
        s.define_block_from_owned_entities(
            vec![EntityType::Line(line)],
            "Widget",
            glam::DVec3::ZERO,
        )
        .unwrap();
        let wires = s.block_preview_wires("Widget");
        assert!(!wires.is_empty(), "a LINE block must tessellate to wires");
    }

    fn line(x: f64) -> EntityType {
        let mut line = Line::new();
        line.start = Vector3::new(x, 0.0, 0.0);
        line.end = Vector3::new(x + 10.0, 5.0, 0.0);
        EntityType::Line(line)
    }

    /// How many times `pass` resolved the tessellation context. Each one
    /// scans the drawing's objects, so a pass over many entities takes one.
    fn contexts_resolved(pass: impl FnOnce()) -> usize {
        let before = crate::scene::TESSELLATION_CONTEXTS.with(|count| count.get());
        pass();
        crate::scene::TESSELLATION_CONTEXTS.with(|count| count.get()) - before
    }

    #[test]
    fn a_long_list_gives_the_wires_of_its_objects_in_order() {
        let mut s = Scene::new();
        let entities: Vec<_> = (0..600).map(|i| line(i as f64)).collect();
        s.define_block_from_owned_entities(entities, "Many", glam::DVec3::ZERO).unwrap();
        let record = s.session.document.block_records.get("Many").unwrap();
        let context = std::cell::OnceCell::new();
        let one_by_one: Vec<_> = record
            .entity_handles
            .iter()
            .filter_map(|&handle| s.session.document.get_entity(handle))
            .filter(|e| matches!(e, EntityType::Line(_)))
            .flat_map(|e| s.tessellate_one_in(&context, e))
            .map(|wire| (wire.name.clone(), wire.points.to_vec(), wire.color))
            .collect();
        assert_eq!(one_by_one.len(), 600);
        let mut together = Vec::new();
        let resolved = contexts_resolved(|| together = s.block_preview_wires("Many"));
        assert_eq!(resolved, 1);
        let together: Vec<_> =
            together.iter().map(|wire| (wire.name.clone(), wire.points.to_vec(), wire.color)).collect();
        assert_eq!(together, one_by_one);
    }

    #[test]
    fn an_edit_preview_resolves_the_context_one_time_for_all_its_entities() {
        let mut s = Scene::new();
        let handles: Vec<_> = (0..25).map(|i| s.add_entity(line(i as f64))).collect();
        let mut wires = Vec::new();
        let resolved = contexts_resolved(|| wires = s.wire_models_for(&handles));
        assert_eq!(wires.len(), 25, "one wire for each line");
        assert_eq!(resolved, 1, "not one for each of the 25 entities");
    }

    #[test]
    fn line_preview_does_not_build_the_block_cache() {
        let mut scene = Scene::new();
        let handle = scene.add_entity(line(0.0));
        assert!(scene.caches.block_defn_cache.borrow().is_empty());
        assert_eq!(scene.wire_models_for(&[handle]).len(), 1);
        assert!(scene.caches.block_defn_cache.borrow().is_empty());
    }

    #[test]
    fn a_large_refedit_thumbnail_keeps_member_order_with_an_isolated_cache() {
        use document::entities::Insert;
        let mut scene = Scene::new();
        scene.define_block_raw("Child", Vector3::ZERO, vec![line(2.0)]);
        let mut body: Vec<_> = (0..512).map(|i| line(i as f64)).collect();
        body.insert(127, EntityType::Insert(Box::new(Insert::new("Child", Vector3::new(700.0, 0.0, 0.0)))));
        scene.define_block_raw("Site", Vector3::ZERO, body);
        scene.session.document.block_records.get_mut("Site").unwrap().flags.is_xref_overlay = true;
        let cold = scene.block_preview_wires("Site");
        assert!(scene.caches.block_defn_cache.borrow().is_empty());
        assert!(scene.caches.draw_depth_cache.borrow().is_none());
        let starts: Vec<_> = cold.iter()
            .filter(|wire| wire.points.len() == 2)
            .map(|wire| wire.points[0][0])
            .collect();
        let mut expected: Vec<_> = (0..512).map(|i| i as f32).collect();
        expected.insert(127, 702.0);
        assert_eq!(starts, expected);
        let _ = scene.active_block_cache_arc();
        let warm = scene.block_preview_wires("Site");
        assert_eq!(cold.len(), warm.len());
        for (one, other) in cold.iter().zip(&warm) {
            assert_eq!(one.name, other.name);
            assert_eq!(one.points, other.points);
            assert_eq!(one.color, other.color);
        }
    }

    #[test]
    fn xref_thumbnail_draws_nested_blocks_without_building_the_scene_cache() {
        use document::entities::Insert;
        let mut scene = Scene::new();
        scene.define_block_raw("Child", Vector3::ZERO, vec![line(2.0)]);
        scene.define_block_raw(
            "Site",
            Vector3::ZERO,
            vec![EntityType::Insert(Box::new(Insert::new("Child", Vector3::new(8.0, 0.0, 0.0))))],
        );
        scene.session.document.block_records.get_mut("Site").unwrap().flags.is_xref = true;
        let wires = scene.block_preview_wires("Site");
        assert!(wires.iter().any(|w| {
            w.points.len() == 2 && w.points[0][0] == 10.0 && w.points[1][0] == 20.0
        }));
        assert!(scene.caches.block_defn_cache.borrow().is_empty());
        assert!(scene.caches.draw_depth_cache.borrow().is_none());
        let _ = scene.active_block_cache_arc();
        let warm = scene.block_preview_wires("Site");
        assert_eq!(wires.len(), warm.len());
        for (cold, cached) in wires.iter().zip(&warm) {
            assert_eq!(cold.points, cached.points);
            assert_eq!(cold.color, cached.color);
        }
    }

    #[test]
    fn changed_overlay_reuses_unchanged_runs_and_replaces_edited_geometry() {
        let mut scene = Scene::new();
        let base_epoch = scene.epochs.geometry_epoch;
        let a = scene.add_entity(line(0.0));
        let b = scene.add_entity(line(100.0));
        let changes = scene.replay_interaction_changes_since(base_epoch).unwrap();
        let first = scene.interaction_overlay_changed_index(base_epoch, &changes, None);
        assert_eq!(first.wires.len(), 2);
        let EntityType::Line(mut moved) = line(200.0) else { unreachable!() };
        moved.common.handle = b;
        assert!(scene.update_entity(EntityType::Line(moved)));
        let changes = scene.replay_interaction_changes_since(base_epoch).unwrap();
        let second = scene.interaction_overlay_changed_index(base_epoch, &changes, None);
        assert_eq!(second.wires.len(), 2);
        assert_eq!(second.wires[second.ranges[&a].start].aabb, first.wires[first.ranges[&a].start].aabb);
        assert!(second.wires[second.ranges[&b].start].aabb[0] > 150.0);
        assert!(!Arc::ptr_eq(&first, &second));
        assert!(Arc::ptr_eq(&second, &scene.interaction_overlay_changed_index(base_epoch, &changes, None)));
        scene.erase_entities(&[a]);
        let changes = scene.replay_interaction_changes_since(base_epoch).unwrap();
        let third = scene.interaction_overlay_changed_index(base_epoch, &changes, None);
        assert!(!third.ranges.contains_key(&a));
        assert_eq!(third.wires.len(), 1);
    }

    #[test]
    fn changed_overlay_uses_geometry_from_the_current_resident_set() {
        let mut scene = Scene::new();
        let base_epoch = scene.epochs.geometry_epoch;
        scene.add_entity(line(0.0));
        let wires = scene.whole_hit_test_wires();
        let changes = scene.replay_interaction_changes_since(base_epoch).unwrap();
        let resolved = contexts_resolved(|| {
            let overlay = scene.interaction_overlay_changed_index(base_epoch, &changes, Some(&wires.wires));
            assert_eq!(overlay.wires.len(), 1);
        });
        assert_eq!(resolved, 0, "current resident geometry needs no new tessellation context");
    }

    #[test]
    fn background_index_can_become_the_base_after_an_intervening_edit() {
        let mut scene = Scene::new();
        scene.add_entity(line(0.0));
        let wires = scene.whole_hit_test_wires();
        let epoch = scene.epochs.geometry_epoch;
        let space = scene.interaction_space_key();
        let source = Arc::as_ptr(&wires.wires) as usize;
        let index = Arc::new(InteractionIndex::build(&wires.wires));
        let added = scene.add_entity(line(100.0));
        assert!(scene.install_prepared_interaction_index_for_space(
            epoch, source, Arc::downgrade(&wires.wires), index, Some(space),
        ));
        let (base_epoch, _, changes) = scene.interaction_overlay_base().unwrap();
        assert_eq!(base_epoch, epoch);
        assert!(changes.iter().any(|&(handle, kind)| handle == added && matches!(kind, ChangeKind::Added)));
    }

    #[test]
    fn an_edit_preview_of_many_entities_equals_the_previews_of_each_one() {
        let mut s = Scene::new();
        let handles: Vec<_> = (0..5).map(|i| s.add_entity(line(i as f64))).collect();
        let together = s.wire_models_for(&handles);
        let one_by_one: Vec<_> = handles
            .iter()
            .flat_map(|handle| s.wire_models_for(std::slice::from_ref(handle)))
            .collect();
        assert_eq!(format!("{together:?}"), format!("{one_by_one:?}"));
    }

    #[test]
    fn a_mirror_preview_resolves_the_context_one_time_for_text_and_other_entities() {
        let mut s = Scene::new();
        let mut handles: Vec<_> = (0..6).map(|i| s.add_entity(line(i as f64))).collect();
        for i in 0..4 {
            let mut text = document::entities::Text::new();
            text.value = format!("T{i}");
            text.height = 2.5;
            handles.push(s.add_entity(EntityType::Text(Box::new(text))));
        }
        let mut parts = (Vec::new(), Vec::new());
        let resolved = contexts_resolved(|| parts = s.mirror_preview_parts(&handles));
        assert_eq!(parts.0.len(), 6, "the lines are the plain part");
        assert!(!parts.1.is_empty(), "the text entities are the text part");
        assert_eq!(resolved, 1, "not one for each of the 10 entities");
    }

    #[test]
    fn a_preview_of_loose_entities_resolves_the_context_one_time() {
        let s = Scene::new();
        let entities: Vec<_> = (0..12).map(|i| line(i as f64)).collect();
        let mut wires = Vec::new();
        let resolved = contexts_resolved(|| wires = s.wires_for_entities(&entities));
        assert_eq!(wires.len(), 12);
        assert_eq!(resolved, 1, "not one for each of the 12 entities");
    }

    #[test]
    fn a_block_thumbnail_resolves_the_context_one_time_for_all_its_entities() {
        let mut s = Scene::new();
        s.define_block_from_owned_entities(
            (0..8).map(|i| line(i as f64)).collect(),
            "Widget",
            glam::DVec3::ZERO,
        )
        .unwrap();
        let mut wires = Vec::new();
        let resolved = contexts_resolved(|| wires = s.block_preview_wires("Widget"));
        assert_eq!(wires.len(), 8);
        assert_eq!(resolved, 1, "not one for each of the 8 entities");
    }

    #[test]
    fn a_pass_that_tessellates_nothing_resolves_no_context() {
        let mut s = Scene::new();
        s.define_block_from_owned_entities(vec![], "Empty", glam::DVec3::ZERO)
            .ok();
        let resolved = contexts_resolved(|| {
            assert!(s.wire_models_for(&[]).is_empty());
            assert!(s
                .wire_models_for(&[document::Handle::new(0xFFFF_FFFF)])
                .is_empty());
            assert!(s.mirror_preview_parts(&[]).0.is_empty());
            assert!(s.wires_for_entities(&[]).is_empty());
            assert!(s.block_preview_wires("Empty").is_empty());
            assert!(s.block_preview_wires("Nope").is_empty());
        });
        assert_eq!(resolved, 0, "no entity, no scan of the drawing's objects");
    }

    #[test]
    fn a_single_entity_still_resolves_its_own_context() {
        let mut s = Scene::new();
        let entity = line(0.0);
        s.add_entity(entity.clone());
        let resolved = contexts_resolved(|| {
            s.tessellate_one(&entity);
            s.tessellate_one(&entity);
        });
        assert_eq!(
            resolved, 2,
            "a call outside a pass takes the current context"
        );
    }
}

/// Label band colours of a table whose cells are picked (grey band, the
/// picked rows and columns in amber) and of a selected table (selection
/// blue); label text and band edges.
const INDICATOR_BAND: [f32; 4] = [173.0 / 255.0, 173.0 / 255.0, 173.0 / 255.0, 1.0];
const INDICATOR_PICKED: [f32; 4] = [1.0, 213.0 / 255.0, 141.0 / 255.0, 1.0];
const INDICATOR_SELECTED: [f32; 4] = [117.0 / 255.0, 147.0 / 255.0, 208.0 / 255.0, 1.0];
const INDICATOR_TEXT: [f32; 4] = [0.04, 0.04, 0.04, 1.0];
/// The cells a fill drag reaches: the picked colour, see-through.
const INDICATOR_FILL_SPAN: [f32; 4] = [1.0, 213.0 / 255.0, 141.0 / 255.0, 0.35];
const INDICATOR_EDGE: [f32; 4] = [235.0 / 255.0, 235.0 / 255.0, 235.0 / 255.0, 1.0];

impl Scene {
    /// Row and column labels round every selected table, and the picked
    /// range's outline in the table whose cells are picked. Screen only.
    pub(super) fn table_indicator_overlay(&self, pixel: f64) -> (Vec<WireModel>, Vec<HatchModel>) {
        let mut wires = Vec::new();
        let mut hatches = Vec::new();
        if !self.table_selected() {
            return (wires, hatches);
        }
        let picked = self.session.table_cells_handle();
        for &handle in &self.session.selection_set.selected_order {
            let Some(EntityType::Table(table)) = self.session.document.get_entity(handle) else {
                continue;
            };
            // A fill drag hides the table behind its grip preview; the
            // range it reaches is the cue, so it stays drawn.
            let fill_drag =
                self.table_edit.table_fill_drag == Some(handle) && self.previews.preview_hidden.contains(&handle);
            // The cell editor hides the table behind its own picture; the
            // labels stay so the edited cell can be placed.
            let cell_edit = self.table_edit.table_cell_editing == Some(handle)
                && self.previews.command_preview_hidden.contains(&handle);
            if self.entity_temporarily_hidden(handle) && !fill_drag && !cell_edit {
                continue;
            }
            let range = (picked == Some(handle))
                .then(|| self.session.selection_set.table_cells.map(|cells| cells.range()))
                .flatten();
            let Some(indicator) =
                crate::entities::table::table_indicator(table, &self.session.document, range)
            else {
                continue;
            };
            let cell_mode = picked == Some(handle);
            for (corners, on) in &indicator.boxes {
                let color = match (cell_mode, on) {
                    (false, _) => INDICATOR_SELECTED,
                    (true, true) => INDICATOR_PICKED,
                    (true, false) => INDICATOR_BAND,
                };
                if let Some(model) = Self::indicator_box(corners, color) {
                    hatches.push(model);
                }
            }
            let name = handle.value().to_string();
            let mut edges = Vec::new();
            for [a, b] in &indicator.lines {
                if !edges.is_empty() {
                    edges.push([f32::NAN; 3]);
                }
                edges.push(a.to_array());
                edges.push(b.to_array());
            }
            let edge_color = if cell_mode {
                INDICATOR_EDGE
            } else {
                self.display_settings.selection_color
            };
            let mut edge_wire = WireModel::solid(name.clone(), edges, edge_color, false);
            edge_wire.plot_visible = false;
            edge_wire.text_verts = Self::indicator_text(&indicator);
            wires.push(edge_wire);
            if fill_drag {
                for corners in &indicator.outlines {
                    if let Some(model) = Self::indicator_box(corners, INDICATOR_FILL_SPAN) {
                        hatches.push(model);
                    }
                }
            }
            // The cell being typed in shows its own box, not the band.
            if cell_edit {
                continue;
            }
            for corners in &indicator.outlines {
                // A band inside each edge of the range: a quarter of the
                // label text height wide, never thinner than 4 pixels.
                let width = (0.25 * indicator.text_height as f64).max(4.0 * pixel) as f32;
                let centre = (corners[0] + corners[2]) * 0.5;
                for k in 0..4 {
                    let (a, b) = (corners[k], corners[(k + 1) % 4]);
                    let mut inward = glam::Vec3::Z.cross((b - a).normalize_or_zero());
                    if inward.dot(centre - a) < 0.0 {
                        inward = -inward;
                    }
                    let inward = inward * width;
                    let band = [a, b, b + inward, a + inward];
                    if let Some(model) = Self::indicator_box(&band, INDICATOR_PICKED) {
                        hatches.push(model);
                    }
                }
            }
        }
        (wires, hatches)
    }

    /// ANNOMONITOR 1: a yellow alert badge with an exclamation bar beside
    /// the text of every dimension whose association no longer resolves
    /// (measured: 17 x 11 px, upright, its middle 13 px right of and 14 px
    /// above the end the text reads to, whatever the text's angle; nothing
    /// at 0, -1 or -2). Screen size.
    pub(super) fn anno_monitor_overlay(&self, pixel: f64) -> Vec<HatchModel> {
        if self.display_settings.anno_monitor != 1 {
            return Vec::new();
        }
        let block = self.content_render_block_handle();
        let dimensions: Vec<Handle> = self
            .session.document
            .objects
            .values()
            .filter_map(|object| match object {
                document::objects::ObjectType::Associative(object) => match &object.data {
                    document::objects::AssociativeData::DimensionAssociation(association) => {
                        Some(association.dimension)
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect();
        let mut out = Vec::new();
        for handle in dimensions {
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            if entity.common().owner_handle != block || self.entity_temporarily_hidden(handle) {
                continue;
            }
            let broken = self
                .dimension_association_status(handle)
                .iter()
                .any(|(_, status)| {
                    !matches!(
                        status,
                        crate::scene::dimension_assoc::ReferenceStatus::Resolved
                    )
                });
            if !broken {
                continue;
            }
            let Some((middle, width, _, angle)) = crate::entities::dimension::as_dimension(entity)
                .and_then(|dim| crate::entities::dimension::text_box(dim, &self.session.document))
            else {
                continue;
            };
            let end_x = middle.x + angle.cos() * width * 0.5;
            let end_y = middle.y + angle.sin() * width * 0.5;
            let left = end_x + 4.5 * pixel;
            let centre = end_y + 14.0 * pixel;
            let rect = |x0: f64, y0: f64, x1: f64, y1: f64| {
                let z = middle.z as f32;
                [
                    glam::Vec3::new(x0 as f32, y0 as f32, z),
                    glam::Vec3::new(x1 as f32, y0 as f32, z),
                    glam::Vec3::new(x1 as f32, y1 as f32, z),
                    glam::Vec3::new(x0 as f32, y1 as f32, z),
                ]
            };
            let badge = rect(left, centre - 5.5 * pixel, left + 17.0 * pixel, centre + 5.5 * pixel);
            // An exclamation mark: a bar over a dot.
            let bar = rect(
                left + 7.0 * pixel,
                centre - 0.5 * pixel,
                left + 10.0 * pixel,
                centre + 4.5 * pixel,
            );
            let dot = rect(
                left + 7.0 * pixel,
                centre - 3.5 * pixel,
                left + 10.0 * pixel,
                centre - 1.5 * pixel,
            );
            if let Some(model) = Self::indicator_box(&badge, [0.996, 0.851, 0.004, 1.0]) {
                out.push(model);
            }
            for mark in [bar, dot] {
                if let Some(model) = Self::indicator_box(&mark, [0.08, 0.08, 0.08, 1.0]) {
                    out.push(model);
                }
            }
        }
        out
    }

    fn indicator_box(corners: &[glam::Vec3; 4], color: [f32; 4]) -> Option<HatchModel> {
        let ring: Vec<[f64; 2]> = corners.iter().map(|c| [c.x as f64, c.y as f64]).collect();
        let mut model = Self::area_preview_hatch(&[ring], false)?;
        model.name = "TABLE_INDICATOR".into();
        model.color = color;
        Some(model)
    }

    fn indicator_text(
        indicator: &crate::entities::table::TableIndicator,
    ) -> Vec<crate::scene::pipeline::text_gpu::TextVertex> {
        let labels = indicator.labels.iter().map(|(text, center)| {
            (
                text.as_str(),
                [center.x as f64, center.y as f64, center.z as f64],
            )
        });
        Self::overlay_text(
            labels,
            indicator.text_height,
            indicator.rotation,
            &indicator.style,
            (0.5, crate::entities::text_support::MTextVAnchor::Middle),
            INDICATOR_TEXT,
        )
    }

    /// Screen-only text for an overlay: each label at its point, at
    /// `height` in drawing units, placed by `anchor` (horizontal fraction,
    /// vertical anchor), in `color`.
    pub(super) fn overlay_text<'a>(
        labels: impl IntoIterator<Item = (&'a str, [f64; 3])>,
        height: f32,
        rotation: f32,
        style: &crate::entities::text_support::ResolvedTextStyle,
        anchor: (f32, crate::entities::text_support::MTextVAnchor),
        color: [f32; 4],
    ) -> Vec<crate::scene::pipeline::text_gpu::TextVertex> {
        use crate::entities::text_support::{layout_mtext, MTextRenderOpts};
        let mut verts = Vec::new();
        let Ok(mut atlas) = crate::scene::text::sdf_atlas::text_atlas().lock() else {
            return verts;
        };
        for (text, at) in labels {
            let layout = layout_mtext(&MTextRenderOpts {
                layer_color: None,
                columns: Default::default(),
                value: text,
                insertion: at,
                height,
                rect_w: 0.0,
                rotation,
                style,
                attach_h_anchor: anchor.0,
                v_anchor: anchor.1,
                line_spacing_factor: 1.0,
                exact_line_spacing: false,
                rectangle_height: 0.0,
                vertical_text: false,
                want_glyph_boxes: false,
                break_long_words: false,
            });
            for stroke in &layout.strokes {
                let Some(run) = stroke.run() else { continue };
                let (quads, _) = crate::scene::text::glyph_quads::layout_glyph_quads(
                    &mut atlas,
                    run.height,
                    run.rotation,
                    run.width_factor,
                    run.oblique,
                    run.tracking,
                    &run.font,
                    run.bold,
                    &run.text,
                );
                crate::scene::pipeline::text_gpu::push_glyph_vertices(
                    &mut verts,
                    &quads,
                    [stroke.origin[0], stroke.origin[1], at[2]],
                    1.0,
                    color,
                    0.0,
                );
            }
        }
        verts
    }
}

#[cfg(test)]
mod table_fill_cue_tests {
    use super::*;

    /// A fill drag hides the table behind its grip preview; the cells it
    /// reaches stay drawn in the picked colour, with a see-through span.
    #[test]
    fn a_fill_drag_keeps_the_picked_range_drawn_over_the_grip_preview() {
        let mut scene = Scene::new();
        let table =
            document::entities::Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 5, 4);
        let handle = scene.add_entity(EntityType::Table(Box::new(table)));
        scene.select_table_cells(crate::scene::TableCellSelection {
            table: handle,
            anchor: (2, 1),
            end: (4, 1),
        });
        let span = |scene: &Scene| {
            scene
                .table_indicator_overlay(0.01)
                .1
                .iter()
                .filter(|hatch| hatch.color == INDICATOR_FILL_SPAN)
                .count()
        };
        let picked = |scene: &Scene| {
            scene
                .table_indicator_overlay(0.01)
                .1
                .iter()
                .filter(|hatch| hatch.color == INDICATOR_PICKED)
                .count()
        };
        assert!(picked(&scene) > 0, "picked cells show their range");
        assert_eq!(span(&scene), 0, "no span outside a fill drag");

        scene.previews.preview_hidden.insert(handle);
        assert_eq!(picked(&scene), 0, "a hidden table draws no range");

        scene.table_edit.table_fill_drag = Some(handle);
        assert!(picked(&scene) > 0, "the fill drag keeps the range drawn");
        assert_eq!(span(&scene), 1, "and lays a see-through span over it");

        scene.previews.preview_hidden.remove(&handle);
        assert_eq!(
            span(&scene),
            0,
            "a stale drag mark adds nothing once the drag ends"
        );
    }

    /// The cell editor hides the table behind its picture; the row and
    /// column labels stay drawn, the edited cell's band does not: the typing
    /// box takes its place.
    #[test]
    fn the_cell_editor_keeps_the_row_and_column_labels() {
        let mut scene = Scene::new();
        let table =
            document::entities::Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 5, 4);
        let handle = scene.add_entity(EntityType::Table(Box::new(table)));
        scene.select_table_cells(crate::scene::TableCellSelection {
            table: handle,
            anchor: (2, 1),
            end: (2, 1),
        });
        let picked = |scene: &Scene| {
            scene
                .table_indicator_overlay(0.01)
                .1
                .iter()
                .filter(|hatch| hatch.color == INDICATOR_PICKED)
                .count()
        };
        scene.set_command_preview_hidden(&[handle]);
        assert_eq!(picked(&scene), 0, "a command preview hides the labels");

        scene.table_edit.table_cell_editing = Some(handle);
        let typing = picked(&scene);
        assert!(typing > 0, "the cell editor keeps them");

        scene.set_command_preview_hidden(&[]);
        scene.table_edit.table_cell_editing = None;
        assert_eq!(picked(&scene), typing + 4, "a shown table has the cell's band too");
    }
}
