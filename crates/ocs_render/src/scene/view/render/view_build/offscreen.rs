//! The picture of a view for a file, off the screen.

use super::*;

const HIGHLIGHT_COLOR: [f32; 4] = [0.0, 0.72, 1.0, 1.0];

impl Scene {
    /// Build a headless off-screen [`Primitive`] for the active layout without
    /// mutating `vp_size`, render aspect, nav-perf, or live selection state.
    pub fn build_offscreen_primitive(
        &self,
        bounds: Rectangle,
        model_render_mode: document::entities::ViewportRenderMode,
        highlight_handles: Option<&rustc_hash::FxHashSet<document::Handle>>,
        paper_space_last: bool,
    ) -> Primitive {
        let canvas = (bounds.width.max(1.0), bounds.height.max(1.0));
        let instances = self.offscreen_instances(canvas, model_render_mode, paper_space_last);

        let mut viewports: Vec<ViewportData> = self.for_a_picture(|| {
            instances
                .iter()
                .filter_map(|inst| self.viewport_data_for(inst, canvas, None, false, false, true))
                .collect()
        });

        // Retain strong Arcs so async background GPU preparation never loses Weak targets.
        for vp in &mut viewports {
            vp.skip_hatch = false;
            vp.force_rasterize = true;
            if vp._wires_copy.is_none() {
                if let Some(wires) = vp.wires.upgrade() {
                    vp._wires_copy = Some(wires);
                }
            }
            if vp._draw_depths_copy.is_none() {
                if let Some(depths) = vp.draw_depths.upgrade() {
                    vp._draw_depths_copy = Some(depths);
                }
            }
        }

        if self.session.current_layout != "Model" && !viewports.is_empty() {
            arrange_sheet(&mut viewports, paper_space_last);
        }

        let mut selection_effect = false;
        let mut selection_color = self.display_settings.selection_color;
        if let Some(hl) = highlight_handles.filter(|s| !s.is_empty()) {
            selection_effect = true;
            selection_color = HIGHLIGHT_COLOR;
            light_objects(&mut viewports, hl);
        }

        Primitive {
            scene_owner: std::sync::Arc::downgrade(&self.epochs.render_lifetime),
            geometry_epoch: self.epochs.geometry_epoch,
            display_scale: Some(std::sync::Arc::clone(&self.view_state.last_display_scale)),
            viewports,
            bg_color: [0.0, 0.0, 0.0, 0.0],
            viewcube_text_color: [1.0, 1.0, 1.0, 1.0],
            selection_color,
            selection_effect,
            selection_glow: true,
            selection_widen: self.display_settings.selection_widen,
            selection_halo: self.display_settings.selection_halo,
            nav_perf: None,
            off_canvas: Vec::new(),
            layer_pick: None,
        }
    }

    /// The views of the active layout: the active tile alone in the Model
    /// layout, the sheet and its viewports in a paper one.
    fn offscreen_instances(
        &self,
        canvas: (f32, f32),
        model_render_mode: document::entities::ViewportRenderMode,
        paper_space_last: bool,
    ) -> Vec<ViewportInstance> {
        if self.session.current_layout == "Model" {
            let tiles = self.view_state.model_tiles.borrow();
            let active = self
                .view_state.active_model_tile
                .get()
                .min(tiles.len().saturating_sub(1));
            vec![ViewportInstance {
                handle: Handle::NULL,
                tile_idx: (!tiles.is_empty()).then_some(active),
                screen_rect: Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: canvas.0,
                    height: canvas.1,
                },
                camera: self.view_state.camera.borrow().clone(),
                render_mode: model_render_mode,
                active: true,
                grid_on: false,
                spacing: crate::scene::ViewSpacing::default(),
                paper_sheet: false,
                sheet_over: false,
            }]
        } else {
            let mut instances = self.active_viewports(canvas.0, canvas.1, model_render_mode);
            // Plotting paper space last draws the whole sheet over the
            // viewports below; no draw-order split then.
            self.push_sheet_over(&mut instances, false, !paper_space_last);
            instances
        }
    }
}

/// Paper space sheet adjustments: strip `paper_printable_area` guide and
/// optionally split the sheet into background fill (first) + content
/// viewports + paper overlay entities (last, matching `draw_viewports_first`).
fn arrange_sheet(viewports: &mut Vec<ViewportData>, paper_space_last: bool) {
    if let Some(wires) = viewports[0]._wires_copy.as_mut() {
        if wires.iter().any(|w| w.name == "paper_printable_area") {
            Arc::make_mut(wires).retain(|w| w.name != "paper_printable_area");
            viewports[0].wires = Arc::downgrade(wires);
            viewports[0].wire_content_id = viewports[0]
                .wire_content_id
                .wrapping_mul(31)
                .wrapping_add(1);
        }
    }

    if paper_space_last && viewports.len() > 1 {
        let sheet = viewports.remove(0);
        let mut bg_sheet = sheet.clone();
        bg_sheet.drop_objects();
        let bg_hatches: Vec<_> = sheet
            .hatches
            .iter()
            .filter(|h| h.draw_depth <= -1.5)
            .cloned()
            .collect();
        bg_sheet.hatches = Arc::new(bg_hatches);
        bg_sheet.skip_background = false;

        let mut overlay_sheet = sheet;
        overlay_sheet.instance_id ^= 0x5053_4f56_4552_4c41;
        overlay_sheet.skip_background = true;
        if overlay_sheet.hatches.iter().any(|h| h.draw_depth <= -1.5) {
            Arc::make_mut(&mut overlay_sheet.hatches).retain(|h| h.draw_depth > -1.5);
        }

        let mut reordered = Vec::with_capacity(viewports.len() + 2);
        reordered.push(bg_sheet);
        reordered.append(viewports);
        reordered.push(overlay_sheet);
        *viewports = reordered;
    }
}

/// Light the objects `hl` in the views of a picture.
fn light_objects(viewports: &mut [ViewportData], hl: &rustc_hash::FxHashSet<document::Handle>) {
    let mut sig: u64 = 0xcbf29ce484222325;
    let mut sorted: Vec<u64> = hl.iter().map(|h| h.value()).collect();
    sorted.sort_unstable();
    for val in sorted {
        sig ^= val;
        sig = sig.wrapping_mul(0x100000001b3);
    }
    let hl_arc = Arc::new(hl.clone());
    for vp in viewports {
        vp.selected_handles = Arc::clone(&hl_arc);
        vp.selection_generation = sig.max(1);
        vp.selected_sig = sig.max(1);

        if vp
            .hatches
            .iter()
            .any(|h| h.entity.is_some_and(|e| hl.contains(&e)))
        {
            for hatch in Arc::make_mut(&mut vp.hatches).iter_mut() {
                if hatch.entity.is_some_and(|e| hl.contains(&e)) {
                    hatch.color = HIGHLIGHT_COLOR;
                    hatch.aci = 0;
                    hatch.line_weight_px = hatch.line_weight_px.max(2.5);
                    if let crate::scene::model::hatch_model::HatchPattern::Gradient {
                        color2,
                        ..
                    } = &mut hatch.pattern
                    {
                        *color2 = HIGHLIGHT_COLOR;
                    }
                }
            }
        }
        outline_wipeouts(vp, hl);
    }
}

/// Highlighted wipeouts may lack a wire border when WIPEOUTFRAME=0;
/// add a cyan perimeter wire so they light up cleanly on GPU too.
fn outline_wipeouts(vp: &mut ViewportData, hl: &rustc_hash::FxHashSet<document::Handle>) {
    if vp
        .wipeout_hatches
        .iter()
        .any(|w| w.entity.is_some_and(|e| hl.contains(&e)))
    {
        let mut extra = Vec::new();
        for wipeout in vp.wipeout_hatches.iter() {
            if wipeout.entity.is_some_and(|e| hl.contains(&e))
                && wipeout.boundary.len() >= 2
            {
                let ox = wipeout.world_origin[0];
                let oy = wipeout.world_origin[1];
                let mut points: Vec<[f64; 3]> = wipeout
                    .boundary
                    .iter()
                    .map(|&[bx, by]| [ox + f64::from(bx), oy + f64::from(by), 0.0])
                    .collect();
                if points.first() != points.last() {
                    if let Some(&first) = points.first() {
                        points.push(first);
                    }
                }
                let mut wire = WireModel::solid_f64(
                    format!("{}", wipeout.entity.unwrap_or(Handle::NULL).value()),
                    points,
                    HIGHLIGHT_COLOR,
                    false,
                );
                wire.line_weight_px = 2.5;
                extra.push(wire);
            }
        }
        if !extra.is_empty() {
            if let Some(wires) = vp._wires_copy.as_mut() {
                Arc::make_mut(wires).extend(extra);
                vp.wires = Arc::downgrade(wires);
                vp.wire_content_id = vp.wire_content_id.wrapping_add(1);
            }
        }
    }
}
