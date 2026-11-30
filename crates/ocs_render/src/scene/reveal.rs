//! The session-only reveal of a saved selection set's members: while the
//! Selection Sets palette's "Show hidden and locked" is on, the picked set's
//! members draw (faded) although their state hides them, and can be picked
//! and edited although their layer is locked. Never saved, no undo step.

use super::*;

impl Scene {
    /// True when `handle` is a revealed member. Tests the empty set first, so
    /// the checks that call it cost nothing while nothing is revealed.
    pub fn is_revealed(&self, handle: Handle) -> bool {
        let revealed = &self.session.visibility.revealed;
        !revealed.is_empty() && revealed.contains(&handle)
    }

    /// Reveal exactly `handles`. Only the handles that change are redrawn;
    /// the document, the undo recording and the modified state do not change.
    pub fn set_revealed(&mut self, handles: &[Handle]) {
        let desired: rustc_hash::FxHashSet<Handle> = handles.iter().copied().collect();
        if desired == self.session.visibility.revealed {
            return;
        }
        let changes: Vec<_> = self
            .session
            .visibility
            .revealed
            .symmetric_difference(&desired)
            .copied()
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        self.session.visibility.revealed = desired;
        // As `set_command_preview_hidden`: visibility only, no edit bookkeeping.
        let epoch = GEOMETRY_EPOCH.fetch_add(1, Ordering::Relaxed);
        if let Some(cache) = self.caches.dynamic_preview_cache.as_mut() {
            if cache.geometry_epoch == self.epochs.geometry_epoch {
                cache.geometry_epoch = epoch;
            }
        }
        self.epochs.geometry_epoch = epoch;
        self.invalidate_projection_bounds();
        for (handle, _) in &changes {
            self.tessellation.tess_memo.borrow_mut().remove(handle);
            self.tessellation
                .resident_tess_memo
                .borrow_mut()
                .remove(handle);
        }
        self.push_geometry_delta(epoch, changes, false);
    }

    /// True when the state of `handle` hides it, the reveal left out: its
    /// layer is off, frozen or left out by LAYWALK, it is invisible, or
    /// HIDEOBJECTS or ISOLATEOBJECTS hides it.
    pub fn state_hides(&self, handle: Handle) -> bool {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return false;
        };
        let common = entity.common();
        common.invisible
            || self.session.visibility.object_isolation.hides(handle)
            || self.layer_hidden(&common.layer)
    }

    /// True when `handle` shows only because it is revealed: a plot, an
    /// export and an off-screen render leave it out, and the screen fades it.
    pub fn reveal_only(&self, handle: Handle) -> bool {
        self.is_revealed(handle) && self.state_hides(handle)
    }

    /// `layer_frozen_in` for the object `handle` on `layer`: a revealed
    /// object's layer is not hidden by LAYWALK; a viewport freeze still hides.
    pub(super) fn entity_layer_frozen_in(
        &self,
        handle: Handle,
        layer: &str,
        frozen: Option<&HashSet<Handle>>,
    ) -> bool {
        if !self.is_revealed(handle) {
            return self.layer_frozen_in(layer, frozen);
        }
        frozen.is_some_and(|frozen| {
            self.session
                .document
                .layers
                .get(layer)
                .is_some_and(|record| frozen.contains(&record.handle))
        })
    }

    /// `interaction_layer_frozen` for the object `handle` on `layer`, with the
    /// LAYWALK part left out for a revealed object.
    pub(super) fn entity_interaction_layer_frozen(&self, handle: Handle, layer: &str) -> bool {
        if !self.is_revealed(handle) {
            return self.interaction_layer_frozen(layer);
        }
        self.interaction_viewport_frozen_layers()
            .is_some_and(|frozen| {
                self.session
                    .document
                    .layers
                    .get(layer)
                    .is_some_and(|record| frozen.contains(&record.handle))
            })
    }

    /// `layer_hidden` for the object `handle` on `layer`: a revealed object's
    /// layer does not hide it.
    pub(super) fn entity_layer_hidden(&self, handle: Handle, layer: &str) -> bool {
        self.layer_hidden(layer) && !self.is_revealed(handle)
    }
}
