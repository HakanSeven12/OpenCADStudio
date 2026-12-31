//! The scale of a sheet viewport: which viewport a command means, its scale and
//! the annotation scale that follows.

use super::*;

impl Scene {
    /// First content viewport handle in the current layout, used as fallback target
    /// when no viewport is active or explicitly selected.
    fn first_viewport_handle(&self) -> Option<Handle> {
        if self.session.current_layout == "Model" {
            return None;
        }
        let layout_block = self.current_layout_block_handle();
        if layout_block.is_null() {
            return None;
        }
        self.session.document.entities().find_map(|e| {
            if let EntityType::Viewport(vp) = e {
                if self.is_content_viewport_in_layout(vp, layout_block) {
                    return Some(vp.common.handle);
                }
            }
            None
        })
    }

    pub(super) fn target_viewport_handle(&self) -> Option<Handle> {
        if self.session.current_layout == "Model" {
            return None;
        }
        self.session.active_viewport
            .filter(|handle| {
                matches!(
                    self.session.document.get_entity(*handle),
                    Some(EntityType::Viewport(_))
                )
            })
            .or_else(|| {
                self.session.selection_set.selected.iter().copied().find(|handle| {
                    matches!(
                        self.session.document.get_entity(*handle),
                        Some(EntityType::Viewport(_))
                    ) && !self.is_sheet_viewport_handle(*handle)
                })
            })
            .or_else(|| self.first_viewport_handle())
    }

    /// Whether `handle` is a layout's own sheet viewport. A viewport of the
    /// current layout is compared with the sheet kept with that layout's
    /// viewports, not looked up among all the drawing's objects: the picked
    /// viewport is asked about on every frame.
    pub fn is_sheet_viewport_handle(&self, handle: Handle) -> bool {
        let Some(EntityType::Viewport(viewport)) = self.session.document.get_entity(handle) else {
            return false;
        };
        if self.session.current_layout != "Model" {
            let (layout_block, sheet, _) = self.paper_viewport_handles();
            if sheet.is_valid() && viewport.common.owner_handle == layout_block {
                return handle == sheet;
            }
        }
        Self::is_sheet_viewport(&self.session.document, viewport)
    }

    pub(super) fn explicit_viewport_handle(&self) -> Option<Handle> {
        if self.session.current_layout == "Model" {
            return None;
        }
        self.session.active_viewport
            .filter(|handle| {
                matches!(
                    self.session.document.get_entity(*handle),
                    Some(EntityType::Viewport(_))
                )
            })
            .or_else(|| {
                self.session.selection_set.selected.iter().copied().find(|handle| {
                    matches!(
                        self.session.document.get_entity(*handle),
                        Some(EntityType::Viewport(_))
                    ) && !self.is_sheet_viewport_handle(*handle)
                })
            })
    }

    /// Handles of every `Scale` object in the drawing (temporary ones
    /// included), without scanning the whole object table on every call.
    pub fn scale_object_handles(&self) -> Arc<Vec<Handle>> {
        let key = (
            self.epochs.geometry_epoch,
            self.epochs.scale_epoch,
            self.session.document.objects.len(),
        );
        if let Some((cached_key, handles)) = self.caches.scale_handle_cache.borrow().as_ref() {
            if *cached_key == key
                && handles.iter().all(|h| {
                    matches!(self.session.document.objects.get(h), Some(ObjectType::Scale(_)))
                })
            {
                return Arc::clone(handles);
            }
        }
        let handles: Vec<Handle> = self
            .session.document
            .objects
            .iter()
            .filter_map(|(handle, object)| matches!(object, ObjectType::Scale(_)).then_some(*handle))
            .collect();
        // Handle order, not the object map's hash order: scales with the same
        // factor ("1:1" and "1'-0\" = 1'-0\"") tie in the nearest-scale pick,
        // and the hash order made a reopened drawing show the other name.
        let mut handles = handles;
        handles.sort_unstable();
        let handles = Arc::new(handles);
        *self.caches.scale_handle_cache.borrow_mut() = Some((key, Arc::clone(&handles)));
        handles
    }

    /// The drawing's `Scale` objects, in handle order.
    pub fn scale_objects(&self) -> impl Iterator<Item = (Handle, &document::objects::Scale)> + '_ {
        let handles = self.scale_object_handles();
        (0..handles.len()).filter_map(move |i| {
            let handle = handles[i];
            match self.session.document.objects.get(&handle) {
                Some(ObjectType::Scale(scale)) => Some((handle, scale)),
                _ => None,
            }
        })
    }

    pub fn viewport_scale_handle(&self, viewport: Handle) -> Option<Handle> {
        self.stored_viewport_scale(viewport)
            .or_else(|| self.nearest_viewport_scale(self.viewport_effective_scale(viewport)?))
    }

    fn stored_viewport_scale(&self, viewport: Handle) -> Option<Handle> {
        self.xrecord_cached(viewport, "ASDK_XREC_ANNOTATION_SCALE_INFO")
            .and_then(|record| record.annotation_scale_handle())
            .filter(|handle| matches!(self.session.document.objects.get(handle), Some(ObjectType::Scale(_))))
    }

    fn nearest_viewport_scale(&self, factor: f64) -> Option<Handle> {
        self.scale_objects()
            .filter(|(_, scale)| !scale.is_temporary)
            .map(|(handle, scale)| (handle, (self.effective_scale_factor(scale) - factor).abs()))
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(handle, _)| handle)
    }

    /// A viewport without an explicit CANNOSCALE infers it from its saved
    /// magnification. Free zoom must not switch annotation representations
    /// or rebuild all references as the camera crosses a named scale.
    pub(super) fn keep_annotation_scale_for_zoom(&mut self, viewport: Handle, new_height: f64) {
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity(viewport) else {
            return;
        };
        if vp.status.locked
            || !new_height.is_finite()
            || new_height <= 1e-9
            || new_height == vp.view_height
            || self.stored_viewport_scale(viewport).is_some()
        {
            return;
        }
        let current = vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);
        let Some(scale) = self.nearest_viewport_scale(current) else {
            return;
        };
        // Leave the document's representation alone while the inference
        // still yields the same answer. A named scale command remains explicit.
        if self.nearest_viewport_scale(vp.height / new_height) != Some(scale) {
            self.session.document.set_viewport_annotation_scale(viewport, scale);
        }
    }

    /// The name of the annotation scale a viewport shows its annotative
    /// objects at.
    pub fn viewport_annotation_scale_name(&self, viewport: Handle) -> Option<String> {
        match self
            .session.document
            .objects
            .get(&self.viewport_scale_handle(viewport)?)
        {
            Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
            _ => None,
        }
    }

    pub(super) fn viewport_annotation_multiplier(&self, viewport: Handle) -> f32 {
        self.viewport_scale_handle(viewport)
            .and_then(|handle| match self.session.document.objects.get(&handle) {
                Some(ObjectType::Scale(scale)) => Some(scale.inverse_factor() as f32),
                _ => None,
            })
            .unwrap_or(self.display_settings.annotation_scale)
    }

    pub fn displayed_annotation_scale_name(&self) -> String {
        if self.session.current_layout == "Model" {
            return self.session.document.header.current_annotation_scale.clone();
        }
        // Same viewport the pill number comes from (active → selected →
        // first-content fallback), so label, number and badge always describe
        // one viewport (#48). Degenerate case: with zero Scale objects the
        // name falls back to paper/"1:1" while the number stays factual.
        // The render paths use displayed_annotation_scale_HANDLE, which stays
        // explicit-only — untouched by this fix.
        self.target_viewport_handle()
            .and_then(|viewport| self.viewport_scale_handle(viewport))
            .and_then(|handle| match self.session.document.objects.get(&handle) {
                Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
                _ => None,
            })
            .or_else(|| {
                self.session.paper_annotation_scale_handle().and_then(|handle| {
                    match self.session.document.objects.get(&handle) {
                        Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
                        _ => None,
                    }
                })
            })
            .unwrap_or_else(|| "1:1".to_string())
    }

    /// Viewports owned by the layout, including its sheet viewport. ALL in
    /// VPLAYER includes both and can reuse the cached ownership index.
    pub fn owned_layout_viewport_handles(&self) -> Vec<Handle> {
        let layout = self.current_layout_block_handle();
        let members = self.block_members();
        members.1.get(&layout).into_iter().flatten().copied()
            .filter(|handle| matches!(
                self.session.document.get_entity(*handle),
                Some(EntityType::Viewport(vp)) if vp.common.owner_handle == layout
            ))
            .collect()
    }

    /// Content viewports only, excluding the layout's own sheet viewport. The
    /// sheet is told by the layout's stored order, not by its number: some
    /// drawings number it 2 and a viewport onto the model 1.
    pub fn layout_viewport_handles(&self) -> Vec<Handle> {
        let layout_block = self.current_layout_block_handle();
        self.session.document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::Viewport(vp) if self.is_content_viewport_in_layout(vp, layout_block) => {
                    Some(vp.common.handle)
                }
                _ => None,
            })
            .collect()
    }

    /// The effective paper-to-model scale (paper units per model unit) that
    /// `viewport` is displaying at right now.
    pub fn viewport_effective_scale(&self, viewport: Handle) -> Option<f64> {
        let EntityType::Viewport(vp) = self.session.document.get_entity(viewport)? else {
            return None;
        };
        Some(crate::scene::vp_effective_scale(
            vp.custom_scale,
            vp.view_height,
            vp.height,
        ))
    }

    /// Display name of the named scale object driving `viewport`, if any.
    pub fn viewport_display_scale_name(&self, viewport: Handle) -> Option<String> {
        let scale_handle = self.viewport_scale_handle(viewport)?;
        match self.session.document.objects.get(&scale_handle) {
            Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
            _ => None,
        }
    }

    pub fn set_viewport_scale_named(&mut self, name: &str) -> Option<Handle> {
        let viewport = self.scale_target_viewport()?;
        self.set_viewport_scale_named_for(viewport, name)
    }

    /// The viewport a scale picked from the list applies to: the active or a
    /// selected one, else the layout's only viewport. With several and none
    /// picked there is none, so no viewport changes behind the user's back.
    pub fn scale_target_viewport(&self) -> Option<Handle> {
        self.explicit_viewport_handle().or_else(|| {
            let (_, _, content) = self.paper_viewport_handles();
            match content.as_slice() {
                [only] => Some(*only),
                _ => None,
            }
        })
    }

    pub fn set_viewport_scale_named_for(&mut self, viewport: Handle, name: &str) -> Option<Handle> {
        // A viewport scale is for a viewport onto the model. The sheet's own
        // viewport shows the paper, and the scale it stores decides which
        // annotative objects on the sheet show.
        if self.is_sheet_viewport_handle(viewport) {
            return None;
        }
        let scale_handle = self.scale_handle_ensuring(name)?;

        // Honor legacy standard ratios without converting custom/file ratios twice.
        let factor = match self.session.document.objects.get(&scale_handle) {
            Some(ObjectType::Scale(scale)) => self.effective_scale_factor(scale),
            _ => return None,
        };

        let locked = matches!(
            self.session.document.get_entity(viewport),
            Some(EntityType::Viewport(vp)) if vp.status.locked
        );

        if locked || factor <= 1.0e-9 {
            return None;
        }
        self.scale_viewport(viewport, factor, Some(scale_handle))
            .then_some(scale_handle)
    }

    /// Scale `viewport` to `factor` paper units per model unit, locked or not,
    /// with `annotation` as its annotation scale when there is one.
    pub(super) fn scale_viewport(
        &mut self,
        viewport: Handle,
        factor: f64,
        annotation: Option<Handle>,
    ) -> bool {
        if let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(viewport) {
            vp.custom_scale = factor;
            vp.view_height = vp.height / factor;
        } else {
            return false;
        }

        if let Some(scale_handle) = annotation {
            self.session
                .document
                .set_viewport_annotation_scale(viewport, scale_handle);
        }

        // Viewport scale changed: the dimensions drawn on the sheet
        // through it measure the same model geometry at a new paper
        // size and have to be re-placed.
        self.notify_viewport_changed(viewport);
        // What follows the viewport's scale is keyed on it (its wire set by
        // annotation scale, its fills and images by scale handle, PSLTSCALE
        // in a uniform): name the viewport alone. Dropping every resident set
        // and every memo re-tessellated the whole model for each viewport.
        self.bump_entities(&[(viewport, ChangeKind::Modified)]);
        true
    }

    /// Scale the active viewport to `factor` paper units per model unit
    /// (ZOOM nXP). A named scale of that factor is linked as its annotation
    /// scale; otherwise the viewport keeps a custom scale.
    pub fn set_viewport_scale_factor(&mut self, factor: f64) -> bool {
        let Some(viewport) = self.explicit_viewport_handle() else {
            return false;
        };
        self.set_viewport_scale_factor_for(viewport, factor)
    }

    /// Scale `viewport` to `factor` paper units per model unit, as
    /// [`Self::set_viewport_scale_factor`] does for the active one.
    pub fn set_viewport_scale_factor_for(&mut self, viewport: Handle, factor: f64) -> bool {
        if self.is_sheet_viewport_handle(viewport) {
            return false;
        }
        let named = self
            .session.document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::Scale(scale)
                    if !scale.is_temporary
                        && (self.effective_scale_factor(scale) - factor).abs()
                            <= 1.0e-9 * factor.max(1.0) =>
                {
                    Some(scale.name.clone())
                }
                _ => None,
            });
        if let Some(name) = named {
            return self.set_viewport_scale_named_for(viewport, &name).is_some();
        }
        match self.session.document.get_entity_mut(viewport) {
            Some(EntityType::Viewport(vp)) if !vp.status.locked && factor > 1.0e-9 => {
                vp.custom_scale = factor;
                vp.view_height = vp.height / factor;
            }
            _ => return false,
        }
        self.notify_viewport_changed(viewport);
        // What follows the viewport's scale is keyed on it (its wire set by
        // annotation scale, its fills and images by scale handle, PSLTSCALE
        // in a uniform): name the viewport alone. Dropping every resident set
        // and every memo re-tessellated the whole model for each viewport.
        self.bump_entities(&[(viewport, ChangeKind::Modified)]);
        true
    }

    pub fn viewport_annotation_scale_synced(&self) -> Option<bool> {
        // Same viewport as the pill number and label (#48).
        let viewport = self.target_viewport_handle()?;
        let EntityType::Viewport(vp) = self.session.document.get_entity(viewport)? else {
            return None;
        };

        let scale = self.viewport_scale_handle(viewport)?;
        let ObjectType::Scale(scale) = self.session.document.objects.get(&scale)? else {
            return None;
        };

        let effective = vp_effective_scale(vp.custom_scale, vp.view_height, vp.height);

        let expected = self.effective_scale_factor(scale);

        Some((effective - expected).abs() <= 1.0e-6 * expected.max(1.0))
    }

    pub fn sync_viewport_annotation_scale(&mut self) -> bool {
        // Same fallback as the pill and the displayed scale name: an active
        // viewport wins, then a picked one, then the first with content.
        let Some(viewport) = self
            .target_viewport_handle()
            .filter(|viewport| !self.is_sheet_viewport_handle(*viewport))
        else {
            return false;
        };
        let Some(scale_handle) = self.viewport_scale_handle(viewport) else {
            return false;
        };
        let factor = match self.session.document.objects.get(&scale_handle) {
            Some(ObjectType::Scale(scale)) => self.effective_scale_factor(scale),
            _ => return false,
        };
        let Some(EntityType::Viewport(vp)) = self.session.document.get_entity_mut(viewport) else {
            return false;
        };
        if vp.status.locked || factor <= 1.0e-9 {
            return false;
        }
        vp.custom_scale = factor;
        vp.view_height = vp.height / factor;
        self.session.document
            .set_viewport_annotation_scale(viewport, scale_handle);
        // Viewport scale changed: the dimensions drawn on the sheet
        // through it measure the same model geometry at a new paper
        // size and have to be re-placed.
        self.notify_viewport_changed(viewport);
        // What follows the viewport's scale is keyed on it (its wire set by
        // annotation scale, its fills and images by scale handle, PSLTSCALE
        // in a uniform): name the viewport alone. Dropping every resident set
        // and every memo re-tessellated the whole model for each viewport.
        self.bump_entities(&[(viewport, ChangeKind::Modified)]);
        true
    }
}
