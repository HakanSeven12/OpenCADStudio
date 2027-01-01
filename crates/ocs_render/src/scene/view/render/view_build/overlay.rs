//! What a view shows over its drawing: the previews of a command, the marks
//! of the selection, and the notes only the screen has.

use super::*;

/// The live overlay of a view.
pub(super) struct ViewOverlay {
    /// Whether the view shows the live overlay.
    pub(super) live: bool,
    pub(super) preview_wires: Arc<Vec<WireModel>>,
    pub(super) halo_wires: Arc<Vec<WireModel>>,
    pub(super) preview_hatches: Arc<Vec<HatchModel>>,
    pub(super) selection_hatches: Arc<Vec<HatchModel>>,
    pub(super) annotation_context_wires: Arc<Vec<WireModel>>,
    pub(super) selected_annotation_context_wires: Arc<Vec<WireModel>>,
}

/// The wires the screen adds beside those the scene holds ready.
struct ScreenNotes {
    clouds: Vec<WireModel>,
    indicators: Vec<WireModel>,
    viewport_areas: Arc<Vec<WireModel>>,
    scene_markers: Arc<Vec<WireModel>>,
    other_scales: Arc<Vec<WireModel>>,
}

impl Scene {
    pub(super) fn view_overlay(&self, view: &ViewFrame<'_>, wires: &ViewWires) -> ViewOverlay {
        let inst = view.inst;
        // A live overlay belongs to one drawing space, but every viewport that
        // displays that space must project the same world-space preview. In a
        // paper layout, model-space overlays go to all content viewports while
        // paper-space overlays stay on the sheet. This also keeps model-space
        // coordinates out of the full-canvas sheet pass (#540).
        let show_live_overlay = view.show_interaction
            && if self.session.current_layout == "Model" {
                true
            } else if self.session.active_viewport.is_some() {
                !inst.paper_sheet
            } else {
                // The sheet's overlay draws on its topmost pass.
                inst.paper_sheet && (inst.sheet_over || wires.sheet_split.is_none())
            };
        let (selected_annotation_context_wires, other_scale_wires, annotation_context_wires) =
            if show_live_overlay {
                let (selected, other_scales) = self.annotation_context_highlight_parts(inst, true);
                (selected, other_scales, self.annotation_context_highlight_wires(inst, false))
            } else {
                (Arc::new(Vec::new()), Arc::new(Vec::new()), Arc::new(Vec::new()))
            };
        view.clock.mark("annotation-highlight");
        // 2D wireframe draws no cloud points; the clouds show their extents
        // and a message there instead (drawn with the live overlays).
        let wireframe_2d = inst.render_mode == document::entities::ViewportRenderMode::Wireframe2D;
        let cloud_2d_wires = if wireframe_2d && show_live_overlay && !inst.paper_sheet {
            self.point_cloud_2d_wires(&wires.concealed)
        } else {
            Vec::new()
        };
        let (indicator_wires, indicator_hatches) = if show_live_overlay {
            let pixel = 2.0 * inst.camera.ortho_size() as f64 / f64::from(inst.screen_rect.height.max(1.0));
            let (wires, mut hatches) = self.table_indicator_overlay(pixel);
            hatches.extend(self.anno_monitor_overlay(pixel));
            (wires, hatches)
        } else {
            (Vec::new(), Vec::new())
        };
        // VPAREAS: the layout viewports' areas, in the Model tab only.
        let viewport_area_wires =
            if show_live_overlay && !inst.paper_sheet && self.session.current_layout == "Model" {
                self.viewport_area_wires()
            } else {
                Arc::new(Vec::new())
            };
        let scene_markers = if show_live_overlay && !inst.paper_sheet {
            self.scene_markers()
        } else {
            Arc::default()
        };
        let mut preview_wires = self.live_wires(
            show_live_overlay,
            ScreenNotes {
                clouds: cloud_2d_wires,
                indicators: indicator_wires,
                viewport_areas: viewport_area_wires,
                scene_markers,
                other_scales: other_scale_wires,
            },
        );
        // What a command points at goes to the halo mask, the rest is drawn.
        let halo_wires = if preview_wires.iter().any(WireModel::is_halo) {
            // Partition by move: the Arc above is a fresh local allocation,
            // so try_unwrap succeeds and no wire is cloned a second time
            // (the fallback clone only fires if it were ever shared).
            let owned_wires: Vec<WireModel> = match Arc::try_unwrap(preview_wires) {
                Ok(wires) => wires,
                Err(shared) => (*shared).clone(),
            };
            let (halo, drawn): (Vec<WireModel>, Vec<WireModel>) =
                owned_wires.into_iter().partition(WireModel::is_halo);
            preview_wires = Arc::new(drawn);
            Arc::new(halo)
        } else {
            Arc::new(Vec::new())
        };
        let selection_hatches = if show_live_overlay {
            self.selected_hatch_overlay_models()
        } else {
            Arc::new(Vec::new())
        };
        let preview_hatches = if show_live_overlay {
            let hatches = Arc::clone(&self.previews.preview_hatches);
            if indicator_hatches.is_empty() {
                hatches
            } else {
                let mut all = (*hatches).clone();
                all.extend(indicator_hatches);
                Arc::new(all)
            }
        } else {
            Arc::new(Vec::new())
        };
        ViewOverlay {
            live: show_live_overlay,
            preview_wires,
            halo_wires,
            preview_hatches,
            selection_hatches,
            annotation_context_wires,
            selected_annotation_context_wires,
        }
    }

    /// The rubber band, the previews, the highlights and the notes in one set.
    fn live_wires(&self, show_live_overlay: bool, notes: ScreenNotes) -> Arc<Vec<WireModel>> {
        let ScreenNotes {
            clouds: cloud_2d_wires,
            indicators: indicator_wires,
            viewport_areas: viewport_area_wires,
            scene_markers,
            other_scales: other_scale_wires,
        } = notes;
        let (interim_wire, command_preview) = self.shown_rubber_band();
        if !show_live_overlay
            || (interim_wire.is_none()
                && command_preview.is_empty()
                && self.highlights.constraint_hover_wires.is_empty()
                && self.highlights.followed_source_wires.is_empty()
                && self.highlights.ducs_face_wires.is_empty()
                && self.highlights.part_hover_wires.is_empty()
                && self.highlights.picked_face_wires.is_empty()
                && self.session.selection_set.boundaries.is_empty()
                && self.highlights.cv_net_wires.is_empty()
                && cloud_2d_wires.is_empty()
                && self.previews.temp_graphics.is_empty()
                && self.previews.kept_temp_graphics.is_empty()
                && self.previews.plugin_overlays.is_empty()
                && indicator_wires.is_empty()
                && viewport_area_wires.is_empty()
                && scene_markers.is_empty()
                && other_scale_wires.is_empty())
        {
            Arc::new(Vec::new())
        } else {
            // Exact capacity over every source extended below (the previous
            // estimate counted only three of them, so the Vec regrew).
            let mut v: Vec<WireModel> = Vec::with_capacity(
                usize::from(interim_wire.is_some())
                    + command_preview.len()
                    + self.highlights.constraint_hover_wires.len()
                    + self.highlights.followed_source_wires.len()
                    + self.highlights.ducs_face_wires.len()
                    + self.highlights.part_hover_wires.len()
                    + self.highlights.picked_face_wires.len()
                    + self.highlights.cv_net_wires.values().map(Vec::len).sum::<usize>()
                    + cloud_2d_wires.len()
                    + self.previews.temp_graphics.len()
                    + self.previews.kept_temp_graphics.len()
                    + self.previews.plugin_overlays.len()
                    + indicator_wires.len()
                    + viewport_area_wires.len()
                    + scene_markers.len()
                    + other_scale_wires.len(),
            );
            if let Some(iw) = interim_wire {
                v.push(iw.clone());
            }
            v.extend(command_preview.into_iter().cloned());
            v.extend(self.highlights.constraint_hover_wires.iter().cloned());
            v.extend(self.highlights.followed_source_wires.iter().cloned());
            v.extend(self.highlights.ducs_face_wires.iter().cloned());
            v.extend(self.highlights.part_hover_wires.iter().cloned());
            v.extend(self.highlights.picked_face_wires.iter().cloned());
            v.extend(self.session.selection_set.boundaries.iter().flat_map(|picked| &picked.outline).map(
                |points| WireModel::halo("boundary", points.clone(), WireModel::SELECTED),
            ));
            v.extend(self.highlights.cv_net_wires.values().flatten().cloned());
            v.extend(cloud_2d_wires);
            v.extend(self.previews.temp_graphics.iter().cloned());
            v.extend(self.previews.kept_temp_graphics.iter().cloned());
            // S09: a plugin's staged provisional overlays draw beside the
            // tool temporary graphics; a REGEN and a tool's own clears never
            // touch them (the overlay store owns their lifetime).
            v.extend(self.previews.plugin_overlays.iter().cloned());
            v.extend(indicator_wires);
            v.extend(viewport_area_wires.iter().cloned());
            v.extend(scene_markers.iter().cloned());
            // A selected annotative object's other scale representations,
            // dimmed and drawn as they are (no halo).
            v.extend(other_scale_wires.iter().cloned());
            Arc::new(v)
        }
    }
}
