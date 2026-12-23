//! Paper-space dimension acquisition and measurement. Acquiring model geometry
//! supplies a viewport scale; sheet-only dimensions retain paper units.

use super::drawing_views::ViewMeasure;
use super::OpenCADStudio;
use crate::command::{DimensionAssociationSource, DimensionPreview};
use crate::entities::dim_override;
use crate::scene::viewport_ref::{AcceptedSnap, MeasurementScale, SnapSourceRef, ViewportFrame};
use document::entities::Dimension;
use document::types::Handle;
use document::EntityType;
use glam::DVec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DimensionMeasureSpace {
    Direct,
    Viewport(ViewportFrame),
    ConflictingViewports,
}

impl OpenCADStudio {
    pub(crate) fn finish_command_click(&mut self, i: usize) {
        let mut selection = self.tabs[i].scene.selection.borrow_mut();
        selection.input.clear_left_buttons();
    }

    pub(crate) fn dimension_measure_space(&self, i: usize) -> DimensionMeasureSpace {
        self.dimension_measure_space_with_candidate(i, None)
    }

    fn dimension_measure_space_with_candidate(
        &self,
        i: usize,
        candidate: Option<ViewportFrame>,
    ) -> DimensionMeasureSpace {
        let scene = &self.tabs[i].scene;
        if scene.session.current_layout == "Model" || scene.session.active_viewport.is_some() {
            return DimensionMeasureSpace::Direct;
        }
        let mut frame: Option<ViewportFrame> = None;
        for f in self
            .accepted_snaps()
            .iter()
            .filter_map(|snap| snap.frame)
            .chain(candidate)
        {
            match frame {
                None => frame = Some(f),
                Some(previous) if previous.viewport == f.viewport => {}
                Some(_) => return DimensionMeasureSpace::ConflictingViewports,
            }
        }
        frame.map_or(
            DimensionMeasureSpace::Direct,
            DimensionMeasureSpace::Viewport,
        )
    }

    /// What the active command says to a pick of `handle` its step cannot
    /// use; `None` when it takes the pick.
    pub(crate) fn entity_pick_refusal(&self, i: usize, handle: Handle) -> Option<crate::command::CmdResult> {
        let tab = &self.tabs[i];
        let options = tab.active_cmd.as_ref()?.entity_pick_options()?;
        options
            .entity_pick_refusal(&tab.scene.session.document, handle)
            .map(crate::command::CmdResult::ReportError)
    }

    /// Reject an incompatible measuring input before it advances the command.
    pub(crate) fn dimension_acquisition_allowed(
        &mut self,
        i: usize,
        viewport: Option<Handle>,
    ) -> bool {
        if !self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.dimension_input().is_some_and(|c| c.measures_through_viewports()))
        {
            return true;
        }
        // Sheet geometry and free sheet points may accompany one viewport.
        // A second viewport would make the measurement scale ambiguous.
        if viewport.is_some_and(|viewport| {
            self.accepted_snaps()
                .iter()
                .filter_map(|s| s.viewport)
                .any(|previous| previous != viewport)
        }) {
            self.command_line.push_error(crate::t!("Model geometry must come from one viewport. Paper-space points can be included.").as_ref());
            return false;
        }
        true
    }

    /// A command can reject a degenerate point without advancing its step.
    pub(crate) fn sync_dimension_snaps(&mut self, i: usize) {
        if let Some(cmd) = self.tabs[i]
            .active_cmd
            .as_ref()
            .filter(|c| c.dimension_input().is_some_and(|c| c.measures_through_viewports()))
        {
            self.point_input.accepted_snaps
                .truncate(cmd.dimension_input().map_or(Vec::new(), |c| c.dimension_acquired_points()).len());
        }
    }

    /// Record each definition point actually acquired by an object pick.
    /// Arcs may supply three angular slots, lines two, and radial picks one.
    pub(crate) fn record_dimension_entity_points(
        &mut self,
        i: usize,
        frame: Option<ViewportFrame>,
        entity: Handle,
        block_path: Vec<Handle>,
    ) {
        let Some(cmd) = self.tabs[i]
            .active_cmd
            .as_ref()
            .filter(|c| c.dimension_input().is_some_and(|c| c.measures_through_viewports()))
        else {
            return;
        };
        let points = cmd.dimension_input().map_or(Vec::new(), |c| c.dimension_acquired_points());
        for paper_point in points.into_iter().skip(self.point_input.accepted_snaps.len()) {
            self.push_accepted_snap(AcceptedSnap {
                paper_point,
                model_point: frame.map_or(paper_point, |f| f.paper_to_model(paper_point)),
                viewport: frame.map(|f| f.viewport),
                frame,
                source: Some(SnapSourceRef {
                    source: DimensionAssociationSource::inferred(entity),
                    block_path: block_path.clone(),
                    snap_type: crate::snap::SnapType::ObjectPick,
                    intersection: None,
                }),
            });
        }
    }

    pub(crate) fn apply_viewport_dimension_measurement(
        &mut self,
        i: usize,
        entity: &mut EntityType,
    ) -> bool {
        if !matches!(entity, EntityType::Dimension(_)) {
            return true;
        }
        let angular = is_angular_dimension(entity);
        let frame = match self.dimension_measure_space(i) {
            DimensionMeasureSpace::Direct => return self.apply_drawing_view_measurement(i, entity, angular),
            DimensionMeasureSpace::ConflictingViewports => {
                self.command_line.push_error(crate::t!("Model geometry must come from one viewport. Paper-space points can be included.").as_ref());
                return false;
            }
            DimensionMeasureSpace::Viewport(f) => f,
        };
        if self.drawing_view_measure(i) != ViewMeasure::Sheet {
            self.command_line.push_error(crate::t!("Measure model geometry through one viewport or on one drawing view, not both.").as_ref());
            return false;
        }
        if angular {
            return true;
        }
        let Some(scale) = self.viewport_dimension_scale(i, entity, frame) else {
            return false;
        };
        // Owner is needed even by DIMASSOC=0's explode path, before insertion.
        entity.common_mut().owner_handle = self.tabs[i].scene.current_layout_block_handle_pub();
        scale.write_to_entity(entity);
        true
    }

    /// A dimension measuring a drawing view reads model lengths: the view is drawn at its
    /// scale, so the length on the sheet is divided by it, the way a viewport's is.
    fn apply_drawing_view_measurement(&mut self, i: usize, entity: &mut EntityType, angular: bool) -> bool {
        let scale = match self.drawing_view_measure(i) {
            ViewMeasure::Sheet => return true,
            ViewMeasure::Isometric => {
                self.command_line.push_error(crate::t!("Lengths and angles on an isometric drawing view are not true. Dimension an orthographic or section view.").as_ref());
                return false;
            }
            ViewMeasure::Mixed if angular => return true,
            ViewMeasure::Mixed => {
                self.command_line.push_error(crate::t!("The points lie on drawing views of different scales. Dimension one scale at a time.").as_ref());
                return false;
            }
            ViewMeasure::Scale(scale) => scale,
        };
        if angular {
            return true;
        }
        let Some(scale) = self.drawing_view_dimension_scale(i, entity, scale) else {
            return false;
        };
        entity.common_mut().owner_handle = self.tabs[i].scene.current_layout_block_handle_pub();
        scale.write_to_entity(entity);
        true
    }

    fn drawing_view_dimension_scale(&self, i: usize, entity: &EntityType, view_scale: f64) -> Option<MeasurementScale> {
        let dimlfac = self.pending_dimension_style_dimlfac(i, entity);
        let scale = MeasurementScale {
            user_lfac: MeasurementScale::user_lfac_for_space(dimlfac, true),
            viewport_compensation: 1.0 / view_scale,
        };
        (scale.paper_factor().is_finite() && scale.paper_factor() > 0.0).then_some(scale)
    }

    fn viewport_dimension_scale(
        &self,
        i: usize,
        entity: &EntityType,
        frame: ViewportFrame,
    ) -> Option<MeasurementScale> {
        let dimlfac = self.pending_dimension_style_dimlfac(i, entity);
        let scale = MeasurementScale {
            user_lfac: MeasurementScale::user_lfac_for_space(dimlfac, true),
            viewport_compensation: frame.paper_to_model_length_factor(),
        };
        (scale.paper_factor().is_finite() && scale.paper_factor() > 0.0).then_some(scale)
    }

    /// Styled dimensions for the placement preview at `cursor`, carrying the
    /// same style and viewport measurement the commit path would apply.
    /// `None` when the active command has no committable dimension at this
    /// stage; an empty list when the candidate geometry or scale is invalid.
    pub(crate) fn dimension_preview_entities(
        &self,
        i: usize,
        cursor: DVec3,
    ) -> Option<Vec<EntityType>> {
        let command = self.tabs[i].active_cmd.as_ref()?;
        let previews = command.dimension_input().and_then(|c| c.dimension_preview(cursor))?;
        let scene = &self.tabs[i].scene;
        let measure_space = if command.dimension_input().is_some_and(|c| c.measures_through_viewports()) {
            // The hovered model snap supplies a provisional viewport only while
            // the second definition point is still being acquired.
            let candidate = if command.dimension_input().is_some_and(|c| c.dimension_placement_pending()) {
                None
            } else {
                self.point_input.vp_snap_frame.filter(|frame| {
                    self.tabs[i]
                        .snap_result
                        .is_some_and(|hit| hit.viewport == Some(frame.viewport))
                })
            };
            self.dimension_measure_space_with_candidate(i, candidate)
        } else {
            DimensionMeasureSpace::Direct
        };
        if matches!(measure_space, DimensionMeasureSpace::ConflictingViewports) {
            return Some(Vec::new());
        }
        // Points on a drawing view preview the model length the commit will give.
        let view_measure = match measure_space {
            DimensionMeasureSpace::Direct
                if command.dimension_input().is_some_and(|c| c.measures_through_viewports()) =>
            {
                self.drawing_view_measure(i)
            }
            _ => ViewMeasure::Sheet,
        };
        let dynamic = !self.constraint_ui.constraint_form_annotational
            && command
                .dimension_input()
                .is_some_and(|c| c.previews_a_constraint());
        let mut entities = Vec::with_capacity(previews.len());
        for DimensionPreview {
            mut entity,
            preserve_base_style,
        } in previews
        {
            if !preserve_base_style {
                crate::scene::creation_style::apply_current_creation_styles(
                    &scene.session.document,
                    &mut entity,
                );
            }
            if dynamic {
                scene.size_as_dynamic_dimension(&mut entity);
            }
            entity.common_mut().owner_handle = scene.current_layout_block_handle_pub();
            if let DimensionMeasureSpace::Viewport(frame) = measure_space {
                if !is_angular_dimension(&entity) {
                    let Some(scale) = self.viewport_dimension_scale(i, &entity, frame) else {
                        return Some(Vec::new());
                    };
                    scale.write_to_entity(&mut entity);
                }
            }
            match view_measure {
                ViewMeasure::Sheet => {}
                ViewMeasure::Isometric => return Some(Vec::new()),
                ViewMeasure::Mixed if is_angular_dimension(&entity) => {}
                ViewMeasure::Mixed => return Some(Vec::new()),
                ViewMeasure::Scale(_) if is_angular_dimension(&entity) => {}
                ViewMeasure::Scale(view_scale) => {
                    let Some(scale) = self.drawing_view_dimension_scale(i, &entity, view_scale) else {
                        return Some(Vec::new());
                    };
                    scale.write_to_entity(&mut entity);
                }
            }
            entities.push(entity);
        }
        Some(entities)
    }

    pub(crate) fn dimension_preview_wires(
        &self,
        i: usize,
        cursor: DVec3,
    ) -> Option<Vec<crate::scene::WireModel>> {
        let entities = self.dimension_preview_entities(i, cursor)?;
        // Degenerate geometry, an invalid scale, or conflicting viewports
        // produce no styled dimension. Returning None lets the command's
        // plain rubber-band preview run, which shows no value to mistrust.
        if entities.is_empty() {
            return None;
        }
        let mut wires = self.tabs[i].scene.wires_for_entities(&entities);
        for wire in &mut wires {
            wire.color = crate::scene::WireModel::CYAN;
            if !wire.text_verts.is_empty() {
                for vertex in &mut wire.text_verts {
                    vertex.color = crate::scene::WireModel::CYAN;
                }
            }
        }
        Some(wires)
    }

    pub(crate) fn try_dimension_viewport_entity_pick(
        &mut self,
        i: usize,
        paper: DVec3,
        aperture_paper: f64,
    ) -> Option<crate::command::CmdResult> {
        let pick = self.tabs[i]
            .scene
            .dimension_pick_through_viewport(paper, aperture_paper)?;
        if !self.dimension_acquisition_allowed(i, Some(pick.frame.viewport)) {
            return Some(crate::command::CmdResult::NeedPoint);
        }
        let command = self.tabs[i].active_cmd.as_mut()?;
        if let Some(c) = command.pick_injection_mut() { c.inject_picked_entity(pick.paper_entity) }
        let result = command.on_entity_pick(pick.entity_handle, pick.paper_point);
        self.record_dimension_entity_points(
            i,
            Some(pick.frame),
            pick.entity_handle,
            pick.block_path,
        );
        Some(result)
    }

    fn pending_dimension_style_dimlfac(&self, i: usize, entity: &EntityType) -> f64 {
        let EntityType::Dimension(dimension) = entity else {
            return 1.0;
        };
        // A dimension continued from one measured through a viewport carries
        // that one's DIMLFAC, which already holds the viewport's scale: its
        // user part is the factor, or the scale is applied twice (#3806).
        if let Some(scale) = MeasurementScale::read(&dimension.base().common.extended_data) {
            return scale.user_lfac;
        }
        dim_override::real(
            &dimension.base().common.extended_data,
            dim_override::DIMLFAC,
        )
        .or_else(|| {
            self.tabs[i]
                .scene
                .session.document
                .dim_styles
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(&dimension.base().style_name))
                .map(|s| s.dimlfac)
        })
        .unwrap_or(1.0)
    }
}

impl OpenCADStudio {
    pub(crate) fn viewport_dimension_snaps(
        &self,
        i: usize,
        dimension: Handle,
    ) -> Vec<Option<AcceptedSnap>> {
        let slots = self.tabs[i]
            .scene
            .dimension_association_slot_points(dimension);
        if slots.is_empty() {
            return Vec::new();
        }
        let measuring = self.accepted_snaps();
        slots
            .iter()
            .enumerate()
            .map(|(index, slot)| {
                let snap = measuring.get(index)?.clone();
                let frame = snap.frame;
                let slot = DVec3::new(slot.x, slot.y, slot.z);
                if snap
                    .paper_point
                    .truncate()
                    .distance_squared(slot.truncate())
                    <= 1e-12
                {
                    return Some(snap);
                }
                Some(AcceptedSnap {
                    paper_point: slot,
                    model_point: frame.map_or(slot, |frame| frame.paper_to_model(slot)),
                    ..snap
                })
            })
            .collect()
    }

    /// Record the viewport association for a dimension that has just been
    /// committed while measuring through a layout viewport.
    ///
    /// The stored reference chains establish dependencies. Only the new
    /// dimension needs a render update; its sources have not changed.
    pub(crate) fn attach_viewport_dimension_association(&mut self, i: usize, dimension: Handle) {
        let snaps = self.viewport_dimension_snaps(i, dimension);
        if snaps.iter().flatten().all(|snap| snap.source.is_none()) {
            return;
        }
        self.tabs[i]
            .scene
            .attach_viewport_dimension_association(dimension, &snaps);
        self.tabs[i]
            .scene
            .bump_entities(&[(dimension, crate::scene::ChangeKind::Modified)]);
    }
}

fn is_angular_dimension(entity: &EntityType) -> bool {
    matches!(
        crate::entities::dimension::as_dimension(entity),
        Some(Dimension::Angular2Ln(_) | Dimension::Angular3Pt(_))
    )
}
