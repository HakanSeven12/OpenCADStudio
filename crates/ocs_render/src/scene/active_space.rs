//! Switching between Model, a sheet and an entered viewport, and keeping the
//! document in step.

use super::*;

/// A page setup never initialized: no paper size and no media name (the
/// reference writes a layout so until it is first opened).
pub fn page_setup_uninitialized(layout: &document::objects::Layout) -> bool {
    layout.paper_size.trim().is_empty() && layout.paper_width <= 0.0 && layout.paper_height <= 0.0
}

/// A layout written as never opened: the page setup fields back to the
/// uninitialized state and no viewports, as the reference stores a layout
/// it has not opened yet. A layout already holding a viewport onto the model
/// (one added by automation) is plainly set up and is written as it is.
pub fn write_layout_unopened(document: &mut document::Document, layout_name: &str) {
    let block = document.objects.values().find_map(|object| match object {
        ObjectType::Layout(layout) if layout.name == layout_name => Some(layout.block_record),
        _ => None,
    });
    let has_model_view = document.entities().any(|entity| {
        matches!(entity, EntityType::Viewport(viewport)
            if Some(viewport.common.owner_handle) == block
                && !Scene::is_sheet_viewport(document, viewport))
    });
    if has_model_view {
        return;
    }
    let fresh = document::objects::Layout::new(layout_name);
    let mut block = Handle::NULL;
    for object in document.objects.values_mut() {
        if let ObjectType::Layout(layout) = object {
            if layout.name == layout_name {
                block = layout.block_record;
                layout.paper_size = fresh.paper_size.clone();
                layout.paper_width = fresh.paper_width;
                layout.paper_height = fresh.paper_height;
                layout.plot_rotation = fresh.plot_rotation;
                layout.plot_paper_units = fresh.plot_paper_units;
                layout.min_limits = fresh.min_limits;
                layout.max_limits = fresh.max_limits;
                layout.min_extents = fresh.min_extents;
                layout.max_extents = fresh.max_extents;
            }
        }
    }
    drop_layout_viewports(document, block);
}

/// Takes a layout's sheet (overall paper) viewport out of its block (entity
/// and membership). Viewports onto the model are the user's drawing and stay:
/// a file may carry them on a layout whose page setup was never filled in.
pub fn drop_layout_viewports(document: &mut document::Document, block: Handle) {
    if block.is_null() {
        return;
    }
    let viewports: Vec<Handle> = document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Viewport(viewport)
                if viewport.common.owner_handle == block
                    && Scene::is_sheet_viewport(document, viewport) =>
            {
                Some(viewport.common.handle)
            }
            _ => None,
        })
        .collect();
    for handle in &viewports {
        document.remove_entity(*handle);
    }
    if let Some(record) = document
        .block_records
        .iter_mut()
        .find(|record| record.handle == block)
    {
        record
            .entity_handles
            .retain(|handle| !viewports.contains(handle));
    }
    for object in document.objects.values_mut() {
        if let ObjectType::Layout(layout) = object {
            if layout.block_record == block {
                layout
                    .viewports
                    .retain(|handle| !viewports.contains(handle));
                if viewports.contains(&layout.viewport) {
                    layout.viewport = Handle::NULL;
                }
            }
        }
    }
}

impl Scene {
    /// Switch the active layout without pretending the document geometry
    /// changed. Resident wire sets already key on block/background, so keeping
    /// `geometry_epoch` stable lets Model and Paper retain their CPU/GPU data
    /// across tab switches. Only caches whose contents genuinely depend on the
    /// active layout or its background are dropped.
    pub fn set_current_layout(&mut self, name: String) {
        if self.session.current_layout != name {
            if self.tessellation.transient_prune_floor.get() == 0 {
                self.prune_idle_views();
            }
            self.session.persist_current_layout_state();
            // An entered viewport belongs to the sheet it sits on. Left set,
            // picks and snaps in the next space (the Block Editor opened from
            // a sheet viewport) still ran through that viewport (#5597).
            self.session.active_viewport = None;
            self.session.current_layout = name;
            self.load_current_layout_state();
            self.sync_active_space_to_document();
            self.recolor_meshes();
            *self.tessellation.wire_cache.borrow_mut() = None;
            *self.caches.interaction_mesh_cache.borrow_mut() = None;
            *self.caches.mesh_pick_lookup_cache.borrow_mut() = None;
            *self.caches.mesh_pick_boxes_cache.borrow_mut() = None;
            // Block references' fills stay: they are kept by interaction
            // space (`interaction_fill_space_key`), which already holds what
            // a layout changes for them, and only their outlines are read.
        }
    }

    pub fn load_current_layout_state(&mut self) {
        self.memos.display_plot_style_cache
            .borrow_mut()
            .retain(|(layout, _), _| layout != &self.session.current_layout);
        self.caches.styled_wire_cache.borrow_mut().clear();
        self.caches.styled_hatch_cache.borrow_mut().clear();
        self.caches.styled_wire_fill_cache.borrow_mut().clear();
        self.session.load_layout_header_fields();
    }

    /// Mirror the active space (Model tile-mode vs a paper layout) into the
    /// document's persisted settings so it round-trips on save: the `$TILEMODE`
    /// header (`show_model_space`) and the `CTAB` current-tab variable. The
    /// header also names the block of the sheet used last, which it keeps in
    /// the Model tab: a save gives that block the name `*Paper_Space`. The
    /// reader restores it via [`current_layout`] on open. Called whenever the
    /// active layout changes; the file otherwise always reopened in Model.
    pub fn sync_active_space_to_document(&mut self) {
        let model = self.session.current_layout == "Model";
        let sheet = self.layout_block_handle(&self.session.current_layout);
        let header = &mut self.session.document.header;
        header.show_model_space = model;
        if !model && !sheet.is_null() {
            header.paper_space_block_handle = sheet;
        }
        crate::entities::drawing_vars::set_saved_active_layout(&mut self.session.document, &self.session.current_layout);
    }

    /// Record the entered viewport (or the sheet, in paper space) as the
    /// current layout's last active viewport, which reopens it (#1670).
    pub fn sync_active_viewport_to_document(&mut self) {
        let Some(handle) = self.session.current_layout_object_handle() else {
            return;
        };
        let sheet = match self.session.document.objects.get(&handle) {
            Some(ObjectType::Layout(layout)) => {
                Self::layout_sheet_viewport_handle(&self.session.document, layout)
            }
            _ => return,
        };
        let active = self.session.active_viewport.unwrap_or(sheet);
        if let Some(ObjectType::Layout(layout)) = self.session.document.objects.get_mut(&handle) {
            layout.viewport = active;
        }
    }

    /// The model viewport the current layout was saved with entered: its
    /// last active viewport when that is an on viewport other than the sheet.
    pub fn saved_entered_viewport(&self) -> Option<Handle> {
        let handle = self.session.current_layout_object_handle()?;
        let Some(ObjectType::Layout(layout)) = self.session.document.objects.get(&handle) else {
            return None;
        };
        let viewport = layout.viewport;
        let sheet = Self::layout_sheet_viewport_handle(&self.session.document, layout);
        if viewport.is_null() || viewport == sheet {
            return None;
        }
        match self.session.document.get_entity(viewport) {
            Some(EntityType::Viewport(vp))
                if vp.common.owner_handle == layout.block_record && !vp.status.is_off =>
            {
                Some(viewport)
            }
            _ => None,
        }
    }
}
