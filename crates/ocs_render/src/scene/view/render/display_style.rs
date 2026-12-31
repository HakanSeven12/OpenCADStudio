//! The wires and fills of a view in the colours of its plot style.

use super::*;

impl Scene {
    /// Returns (entity_color, pattern_length, pattern, line_weight_px, aci).
    pub(in crate::scene) fn render_style(
        &self,
        e: &EntityType,
    ) -> ([f32; 4], f32, [f32; 8], f32, u8) {
        let (color, pl, pat, lw, aci) = render_style_for(&self.session.document, e);
        let bg = self.current_bg();
        // Objects on a locked layer are dimmed toward the background so they
        // read as "not editable" (they stay visible and snappable).
        let adapted = adapt_to_bg(color, bg);
        let final_color = if layer_locked(&self.session.document, e) {
            crate::scene::cache::block_cache::layer_lock_fade(adapted, bg, self.display_options())
        } else {
            adapted
        };
        (final_color, pl, pat, lw, aci)
    }

    /// How many wire sets one frame of the shown layout draws at most: the
    /// sheet's and one for every content viewport, each of which can have a
    /// set of its own (a scale, a set of frozen layers). A cache of the
    /// copies made from those sets has to hold that many, or it empties and
    /// fills again on every frame, as the resident sets did (#1769).
    pub(in crate::scene) fn frame_wire_set_count(&self) -> usize {
        if self.session.current_layout == "Model" {
            1
        } else {
            self.paper_viewport_handles().2.len() + 1
        }
    }

    /// Entries the display plot style caches hold before they are emptied:
    /// every set of a frame, and the shared base its viewports draw.
    fn display_style_cache_limit(&self) -> usize {
        DISPLAY_STYLE_CACHE_LIMIT.max(self.frame_wire_set_count() + 2)
    }

    pub(super) fn display_plot_style(&self) -> Option<Arc<crate::catalog::plot_style::PlotStyleTable>> {
        // Model has a page setup of its own, so it can show its plot styles too.
        let settings = self.session.effective_plot_settings()?;
        if !settings.flags.show_plot_styles || settings.current_style_sheet.is_empty() {
            return None;
        }
        let key = (
            self.session.current_layout.clone(),
            settings.current_style_sheet.to_ascii_lowercase(),
        );
        if let Some(style) = self.memos.display_plot_style_cache.borrow().get(&key) {
            return style.clone();
        }
        let base = crate::entities::common::drawing_dir(&self.session.document);
        let style = crate::catalog::plot_style::PlotStyleTable::load_named_at(
            &settings.current_style_sheet,
            base,
        )
        .ok()
        .map(Arc::new);
        self.memos.display_plot_style_cache
            .borrow_mut()
            .insert(key, style.clone());
        style
    }

    /// Give `color`, drawn for colour index `aci`, the displayed plot style's
    /// colour and screening. A colour faded toward the background (a locked
    /// layer, a reference, REFEDIT) keeps its fade: the style's colour is
    /// faded by the same share, `fade` when given, else the share `color`
    /// shows. Returns that share, for the glyphs of the same wire.
    fn apply_display_plot_style(
        &self,
        color: &mut [f32; 4],
        aci: u8,
        style: &crate::catalog::plot_style::PlotStyleTable,
        fade: Option<f32>,
    ) -> Option<f32> {
        if aci == 0 {
            return None;
        }
        let background = if self.session.current_layout == "Model" {
            self.view_state.bg_color
        } else {
            self.view_state.paper_bg_color
        };
        let fade = fade.or_else(|| index_fade_share(*color, aci, background));
        if let Some(rgb) = style.resolve_color(aci) {
            color[..3].copy_from_slice(&rgb);
        }
        let screening = style.resolve_screening(aci);
        for (channel, paper) in color[..3].iter_mut().zip(background[..3].iter()) {
            *channel = *channel * screening + *paper * (1.0 - screening);
            if let Some(share) = fade {
                *channel = *channel * (1.0 - share) + *paper * share;
            }
        }
        fade
    }

    pub(super) fn display_styled_wires(
        &self,
        source: Arc<Vec<WireModel>>,
        source_gen: u64,
    ) -> (Arc<Vec<WireModel>>, u64) {
        let Some(style) = self.display_plot_style() else {
            return (source, source_gen);
        };
        let key = (source_gen, style.name.to_ascii_lowercase());
        if let Some((gen, wires)) = self.caches.styled_wire_cache.borrow().get(&key) {
            return (Arc::clone(wires), *gen);
        }
        // A repeated block's further copies are stubs drawn from their
        // prototype: the prototype is recoloured once and every copy keeps
        // pointing at it, so each copy takes the style (#2030) without being
        // expanded into wires of its own. Expanding them made a copy of every
        // block placement for each viewport of a sheet.
        let mut prototypes = rustc_hash::FxHashMap::default();
        let mut wires = source.as_ref().clone();
        for wire in &mut wires {
            self.display_style_wire(wire, &style, &mut prototypes);
        }
        let wires = Arc::new(wires);
        let gen = crate::scene::WIRE_CONTENT_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let limit = self.display_style_cache_limit();
        let mut cache = self.caches.styled_wire_cache.borrow_mut();
        if cache.len() >= limit {
            cache.clear();
        }
        cache.insert(key, (gen, Arc::clone(&wires)));
        (wires, gen)
    }

    /// [`Scene::display_styled_wires`] for the plain points of a set.
    pub(super) fn display_styled_points(
        &self,
        points: Arc<crate::scene::point_table::PointTable>,
    ) -> Arc<crate::scene::point_table::PointTable> {
        let Some(style) = self.display_plot_style().filter(|_| !points.is_empty()) else {
            return points;
        };
        let name = style.name.to_ascii_lowercase();
        self.derived_points(points, ("plot style", name), |points| {
            points.restyled(|template| {
                self.display_style_wire(template, &style, &mut Default::default());
            })
        })
    }

    /// The points of a sheet that go under or over its content viewports.
    pub(super) fn split_points(
        &self,
        points: Arc<crate::scene::point_table::PointTable>,
        split: &crate::scene::paper::SheetSplit,
        over: bool,
    ) -> Arc<crate::scene::point_table::PointTable> {
        self.derived_points(points, ("sheet split", split.key, over), |points| {
            points.without(|row| split.is_over(row.handle.value()) != over)
        })
    }

    /// [`Scene::display_styled_wires`] for wires no other view shares: a
    /// view's overlay, recoloured in place.
    pub(super) fn display_styled_overlay(&self, mut wires: Vec<WireModel>) -> Vec<WireModel> {
        if let Some(style) = self.display_plot_style() {
            let mut prototypes = rustc_hash::FxHashMap::default();
            for wire in &mut wires {
                self.display_style_wire(wire, &style, &mut prototypes);
            }
        }
        wires
    }

    /// [`Scene::display_styled_wires`] for one wire: a stub is given its
    /// prototype recoloured (once for every copy that `prototypes` has seen
    /// it in), any other wire its style's colour, lineweight and fill.
    fn display_style_wire(
        &self,
        wire: &mut WireModel,
        style: &crate::catalog::plot_style::PlotStyleTable,
        prototypes: &mut rustc_hash::FxHashMap<*const Vec<WireModel>, Arc<Vec<WireModel>>>,
    ) {
        if let Some(stub) = wire.stub().cloned() {
            let key = Arc::as_ptr(&stub.prototype);
            let styled = match prototypes.get(&key) {
                Some(styled) => Arc::clone(styled),
                None => {
                    let mut copy = stub.prototype.as_ref().clone();
                    for child in &mut copy {
                        self.display_style_wire(child, style, prototypes);
                    }
                    let copy = Arc::new(copy);
                    prototypes.insert(key, Arc::clone(&copy));
                    copy
                }
            };
            wire.set_stub(Some(Arc::new(crate::scene::model::instance_model::InstanceStub {
                prototype: styled,
                delta: stub.delta,
                depth_delta: stub.depth_delta,
                linear: stub.linear,
            })));
            return;
        }
        let fade = self.apply_display_plot_style(&mut wire.color, wire.aci, style, None);
        if wire.aci > 0 {
            if wire.fill_is_2d_solid
                && style
                    .aci_entries
                    .get(wire.aci as usize)
                    .is_some_and(|entry| (65..=72).contains(&entry.fill_style))
                && (!wire.fill_tris.is_empty() || !wire.fill_tris_low.is_empty())
            {
                wire.fill_tris.clear();
                wire.fill_tris_low.clear();
            }
            if let Some(mm) = style.resolve_lineweight(wire.aci) {
                wire.line_weight_px = mm * MM_TO_PX;
            }
            let aci = wire.aci;
            // Reaching the glyphs mutably copies the wire's shared geometry:
            // only a wire that has glyphs pays it. A run of a colour of its
            // own fades as the text does.
            if !wire.text_verts.is_empty() {
                for vertex in &mut wire.text_verts {
                    self.apply_display_plot_style(&mut vertex.color, aci, style, fade);
                }
            }
        }
    }

    pub(super) fn display_styled_hatches(
        &self,
        source: Arc<Vec<HatchModel>>,
        wire_fills: Option<&Arc<Vec<HatchModel>>>,
        pattern_scale: f32,
    ) -> Arc<Vec<HatchModel>> {
        let Some(style) = self.display_plot_style() else {
            return source;
        };
        // A floating viewport camera edit advances the document epoch,
        // but the world-space fills themselves have no camera. Keep their
        // exact source, plot style and (for fill overrides) pattern scale
        // in the key. An edit of anything else ends the camera-only run.
        let epoch = self.epochs.viewport_frame_epoch(Handle::NULL);
        let overrides_fill = style.aci_entries.iter().any(|entry| (64..=72).contains(&entry.fill_style));
        let key = (
            epoch,
            Arc::as_ptr(&source) as usize,
            wire_fills.map_or(0, |fills| Arc::as_ptr(fills) as usize),
            style.name.to_ascii_lowercase(),
            if overrides_fill { pattern_scale.to_bits() } else { 0 },
        );
        if let Some(hatches) = self.caches.styled_hatch_cache.borrow().get(&key) {
            return Arc::clone(&hatches.models);
        }
        let mut hatches = source.as_ref().clone();
        for hatch in &mut hatches {
            let fade = self.apply_display_plot_style(&mut hatch.color, hatch.aci, &style, None);
            if hatch.aci > 0 {
                if matches!(
                    hatch.pattern,
                    crate::scene::model::hatch_model::HatchPattern::Solid
                ) {
                    if let Some(fill_style) =
                        style.aci_entries.get(hatch.aci as usize).and_then(|entry| {
                            crate::scene::model::hatch_model::plot_style_fill_pattern(
                                entry.fill_style,
                            )
                        })
                    {
                        hatch.pattern = fill_style;
                        hatch.scale = pattern_scale;
                    }
                }
                if let Some(mm) = style.resolve_lineweight(hatch.aci) {
                    hatch.line_weight_px = mm * MM_TO_PX;
                }
                if let crate::scene::model::hatch_model::HatchPattern::Gradient { color2, .. } =
                    &mut hatch.pattern
                {
                    self.apply_display_plot_style(color2, hatch.aci, &style, fade);
                }
            }
        }
        if let Some(wire_fills) = wire_fills {
            hatches.extend(wire_fills.iter().cloned());
        }
        let hatches = Arc::new(hatches);
        let limit = self.display_style_cache_limit() * 2;
        let mut cache = self.caches.styled_hatch_cache.borrow_mut();
        cache.retain(|(stamp, _, _, _, _), _| *stamp == epoch);
        if cache.len() >= limit {
            cache.clear();
        }
        cache.insert(key, crate::scene::StyledHatches {
            _source: Arc::downgrade(&source),
            _fills: wire_fills.map(Arc::downgrade),
            models: Arc::clone(&hatches),
        });
        hatches
    }

    pub(super) fn display_styled_wire_fills(
        &self,
        wires: &Arc<Vec<WireModel>>,
        source_gen: u64,
        pattern_scale: f32,
    ) -> Option<Arc<Vec<HatchModel>>> {
        let style = self.display_plot_style()?;
        // Only a patterned plot style can turn a solid wire into a hatch.
        // In particular a plain monochrome sheet need not scan every wire
        // each time the viewport's effective scale changes.
        if !style.aci_entries.iter().any(|entry| (65..=72).contains(&entry.fill_style)) {
            return None;
        }
        // Depth generation rides in the key: the fills below compose their
        // depth from the live depth map, which can move independently of the
        // wire set (a DRAWORDER edit re-ranks without retessellating).
        let key = (
            source_gen,
            style.name.to_ascii_lowercase(),
            pattern_scale.to_bits(),
            self.draw_depth_generation(),
        );
        if let Some(hatches) = self.caches.styled_wire_fill_cache.borrow().get(&key) {
            return Some(Arc::clone(hatches));
        }
        let depths = self.draw_depth_map();
        let mut hatches = Vec::new();
        for wire in wires
            .iter()
            .filter(|wire| wire.fill_is_2d_solid && wire.aci > 0)
        {
            let Some(pattern) = style.aci_entries.get(wire.aci as usize).and_then(|entry| {
                (65..=72)
                    .contains(&entry.fill_style)
                    .then(|| {
                        crate::scene::model::hatch_model::plot_style_fill_pattern(entry.fill_style)
                    })
                    .flatten()
            }) else {
                continue;
            };
            let mut color = wire.color;
            self.apply_display_plot_style(&mut color, wire.aci, &style, None);
            let line_weight_px = style
                .resolve_lineweight(wire.aci)
                .map(|mm| mm * MM_TO_PX)
                .unwrap_or(wire.line_weight_px);
            for (triangle_index, triangle) in wire.fill_tris.as_chunks::<3>().0.iter().enumerate() {
                let mut boundary = Vec::with_capacity(4);
                for (point_index, point) in triangle.iter().enumerate() {
                    let index = triangle_index * 3 + point_index;
                    let low = wire.fill_tris_low.get(index).copied().unwrap_or([0.0; 3]);
                    boundary.push([point[0] + low[0], point[1] + low[1]]);
                }
                boundary.push(boundary[0]);
                hatches.push(HatchModel {
                    entity: None,
                    effective_layer: wire.effective_layer().cloned(),
                    pattern_origin: None,
                    render_instance: wire.render_instance.as_deref().copied(),
                    world_origin: [0.0, 0.0],
                    boundary: Arc::new(boundary),
                    boundary_wcs: None,
                    fill_plane: None,
                    fill_plane_boundary: None,
                    boundary_exterior: None,
                    boundary_sources: None,
                    boundary_paths: None,
                    style: document::entities::HatchStyleType::Normal,
                    pattern: pattern.clone(),
                    name: "PLOTSTYLE".to_string(),
                    color,
                    aci: 0,
                    line_weight_px,
                    angle_offset: 0.0,
                    scale: pattern_scale,
                    // Compose against the scene graph exactly like the wire
                    // pipeline does. The raw depth_override is a per-block
                    // child label (or None for top-level wires) — either way
                    // it would place the fill outside its host's depth band
                    // and let sibling wipes/masks bury it.
                    draw_depth: crate::scene::pipeline::wire_gpu::wire_draw_depth(wire, &depths),
                });
            }
        }
        let hatches = Arc::new(hatches);
        let limit = self.display_style_cache_limit();
        let mut cache = self.caches.styled_wire_fill_cache.borrow_mut();
        if cache.len() >= limit {
            cache.clear();
        }
        cache.insert(key, Arc::clone(&hatches));
        Some(hatches)
    }
}
