//! What `Session` answers and changes that moved from the scene's
//! `mod.rs`: it reads and writes only the session.

use crate::*;
use document::objects::ObjectType;
use document::{EntityType, Handle};
use rustc_hash::FxHashSet as HashSet;

impl Session {
    pub fn load_layout_header_fields(&mut self) {
        if self.current_layout == "Model" {
            return;
        }
        if let Some((flags, insertion_base, min_extents, max_extents, min_limits, max_limits)) =
            self.document.objects.values().find_map(|object| {
                let ObjectType::Layout(layout) = object else {
                    return None;
                };
                (layout.name == self.current_layout).then_some((
                    layout.flags,
                    layout.insertion_base,
                    layout.min_extents,
                    layout.max_extents,
                    layout.min_limits,
                    layout.max_limits,
                ))
            })
        {
            self.document.header.paper_space_linetype_scaling = flags & 1 != 0;
            self.document.header.paper_space_limit_check = flags & 2 != 0;
            self.document.header.paper_space_insertion_base =
                document::types::Vector3::new(insertion_base.0, insertion_base.1, insertion_base.2);
            self.document.header.paper_space_extents_min =
                document::types::Vector3::new(min_extents.0, min_extents.1, min_extents.2);
            self.document.header.paper_space_extents_max =
                document::types::Vector3::new(max_extents.0, max_extents.1, max_extents.2);
            self.document.header.paper_space_limits_min =
                document::types::Vector2::new(min_limits.0, min_limits.1);
            self.document.header.paper_space_limits_max =
                document::types::Vector2::new(max_limits.0, max_limits.1);
        }
    }

    pub fn persist_current_layout_state(&mut self) {
        if self.current_layout == "Model" {
            return;
        }
        let header = &self.document.header;
        let psltscale = header.paper_space_linetype_scaling;
        let plimcheck = header.paper_space_limit_check;
        let insertion_base = header.paper_space_insertion_base;
        let min_extents = header.paper_space_extents_min;
        let max_extents = header.paper_space_extents_max;
        let min_limits = header.paper_space_limits_min;
        let max_limits = header.paper_space_limits_max;
        for object in self.document.objects.values_mut() {
            let ObjectType::Layout(layout) = object else {
                continue;
            };
            if layout.name == self.current_layout {
                layout.flags = if psltscale {
                    layout.flags | 1
                } else {
                    layout.flags & !1
                };
                layout.flags = if plimcheck {
                    layout.flags | 2
                } else {
                    layout.flags & !2
                };
                layout.insertion_base = (insertion_base.x, insertion_base.y, insertion_base.z);
                layout.min_extents = (min_extents.x, min_extents.y, min_extents.z);
                layout.max_extents = (max_extents.x, max_extents.y, max_extents.z);
                layout.min_limits = (min_limits.x, min_limits.y);
                layout.max_limits = (max_limits.x, max_limits.y);
                break;
            }
        }
    }

    /// The MTEXT the in-place editor replaces while it is open.
    pub fn mtext_editor_hidden(&self) -> Option<Handle> {
        self.visibility.mtext_editor_hidden
    }

    /// True if a selected entity is a viewport onto the model. The current
    /// layout's own sheet viewport is not one: it takes no viewport scale.
    /// Used to enable the scale picker when a viewport is selected in paper space.
    pub fn has_selected_viewport(&self) -> bool {
        let is_viewport = |handle: Handle| {
            matches!(self.document.get_entity(handle), Some(EntityType::Viewport(_)))
        };
        if !self.selection_set.selected.iter().any(|&handle| is_viewport(handle)) {
            return false;
        }
        let sheet = self
            .find_layout(|name| name == self.current_layout)
            .map(|(_, layout)| {
                crate::entities::layout_sheet::layout_sheet_viewport_handle(&self.document, layout)
            })
            .unwrap_or(Handle::NULL);
        self.selection_set
            .selected
            .iter()
            .any(|&handle| handle != sheet && is_viewport(handle))
    }

    /// Whether `viewport`'s display is locked against zoom and scale changes.
    pub fn viewport_display_locked(&self, viewport: Handle) -> bool {
        matches!(
            self.document.get_entity(viewport),
            Some(EntityType::Viewport(vp)) if vp.status.locked
        )
    }

    /// The visible-layer set walked in space `space`, if that space is walked.
    pub fn space_layer_walk(&self, space: u64) -> Option<&HashSet<Handle>> {
        self.visibility.layer_walk.visible.get(&space)
    }

    /// Install or remove (`None`) the walk set for space `space`. Pure state:
    /// the caller bumps the geometry epoch so every derived cache rebuilds.
    pub fn set_space_layer_walk(&mut self, space: u64, visible: Option<HashSet<Handle>>) {
        match visible {
            Some(visible) => {
                self.visibility.layer_walk.visible.insert(space, visible);
            }
            None => {
                self.visibility.layer_walk.visible.remove(&space);
            }
        }
    }

    /// Drop walks for every space but `keep` — the app guarantees only the
    /// interactively walked space is ever hidden.
    pub fn clear_other_space_layer_walks(&mut self, keep: u64) {
        self.visibility.layer_walk.visible.retain(|space, _| *space == keep);
    }

    /// Drop every walk set. The pallet's cleanup path calls this on every
    /// close, so a drawing can never be left half-hidden.
    pub fn clear_all_layer_walks(&mut self) {
        self.visibility.layer_walk.visible.clear();
    }

    /// Whether any space currently has a walk set.
    pub fn layer_walk_active(&self) -> bool {
        !self.visibility.layer_walk.visible.is_empty()
    }

    /// True when `handle`'s entity is a toolset record
    /// (`ExtendedEntityData::toolset_record`). A copy needs records of its
    /// own for what the object refers to, so copying skips it; whether it can
    /// be moved is for [`Self::stays_put`].
    pub fn is_fixed_in_place(&self, handle: Handle) -> bool {
        matches!(
            self.document.get_entity(handle),
            Some(EntityType::Extended(x))
                if x.data.toolset_record().is_some()
        )
    }

    /// True when `t` cannot move `handle`: its class data cannot follow, and
    /// moving only the cached picture would leave the object where it was
    /// (#3394). Transform paths skip it.
    pub fn stays_put(&self, handle: Handle, t: &ocs_model::entities::transform::EntityTransform) -> bool {
        self.is_fixed_in_place(handle) && !ocs_model::entities::arch::follows(&self.document, handle, t)
    }

    /// True when `handle` addresses a reference-only entity (API v9):
    /// plugin-owned display geometry the built-in edit paths treat like a
    /// locked-layer entity while its owning plugin keeps write access through
    /// the plugin host API. Absent entities are never reference-only.
    pub fn is_reference_only(&self, handle: Handle) -> bool {
        self.visibility.reference_only.is_marked(handle) && self.document.get_entity(handle).is_some()
    }

    /// Insert or remove `handle` in the scene-scoped designation set,
    /// returning whether membership changed. Pure storage: no epoch bump, no
    /// undo bookkeeping — those belong to the callers (the plugin host API
    /// mutation and the history channels).
    pub fn set_reference_only_membership(&mut self, handle: Handle, on: bool) -> bool {
        self.visibility.reference_only.set(handle, on)
    }
}

impl Session {
    /// The name of the locked layer `handle` sits on, if any (for messages).
    pub fn locked_layer_name(&self, handle: Handle) -> Option<String> {
        let name = self.document
            .get_entity(handle)
            .map(|e| e.common().layer.clone())?;
        let locked = self.document
            .layers
            .get(&name)
            .map(|l| l.is_locked())
            .unwrap_or(false);
        (locked && !self.is_revealed(handle)).then_some(name)
    }
}
