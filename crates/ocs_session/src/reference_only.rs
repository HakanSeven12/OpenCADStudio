//! Reference-only designation (API v9).
//!
//! A reference-only entity is plugin-owned display geometry: it renders and
//! snaps normally, but the built-in edit paths treat it like an entity on a
//! locked layer — no grips, no click picking (a click passes through to the
//! editable entity underneath), and user-driven writes refuse it. The owning
//! plugin keeps full write access through the plugin host API, so it can
//! refresh derived geometry in place.
//!
//! Storage is a scene-scoped in-memory set of entity handles — the host
//! writes nothing of its own into the saved DWG/DXF: no APPID registration,
//! no XDATA marker on the entity, no host-owned state a saved file depends
//! on. The set lives and dies with the scene (per drawing tab): closing a
//! tab forgets its designations, and a freshly opened drawing starts
//! undesignated. The owning plugin re-marks its entities when the host
//! dispatches the document-opened notification (API v9's
//! `BuiltinPlugin::on_notification` surface), which makes the in-memory
//! designation fully equivalent to a persisted one for its use case.
//!
//! Undo keeps the entity-write contract: a designation change performed
//! inside a plugin-opened `push_undo` scope joins that scope, a scope-less
//! change is one undo step of its own, and undo/redo restores the
//! designation with the entities it belongs to. Because the set is not part
//! of the document, set mutations are recorded as explicit first-touch
//! before-images on the history delta (see
//! `DeltaSnapshot::reference_designations`), the same channel pattern
//! `parametric_constraints` uses.

use document::types::Handle;
use rustc_hash::FxHashSet;

/// The in-memory designation set a session holds.
///
/// Deliberately tiny: a plain set of handles plus the operations the scene,
/// the plugin host and the history channels use. Not `Serialize` — the set
/// is never written anywhere and never leaves the process.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ReferenceOnlyDesignation {
    handles: FxHashSet<Handle>,
}

impl ReferenceOnlyDesignation {
    /// Raw membership (by handle) — the caller guarantees the entity exists,
    /// or accepts a stale entry; [`Scene::is_reference_only`] does the
    /// existential check.
    pub fn is_marked(&self, handle: Handle) -> bool {
        self.handles.contains(&handle)
    }

    /// Insert or remove `handle`, returning whether the membership changed.
    /// Idempotent: re-marking a designated handle reports `false` and touches
    /// nothing, which is what terminates the re-mark loop driven by the
    /// document-changed notification dispatch.
    pub fn set(&mut self, handle: Handle, on: bool) -> bool {
        if on {
            self.handles.insert(handle)
        } else {
            self.handles.remove(&handle)
        }
    }

    /// Forget `handle` — called when its entity is erased so the set never
    /// leaks an entry for a removed entity. The undo channels restore the
    /// entry together with the entity on undo.
    pub fn remove(&mut self, handle: Handle) {
        self.handles.remove(&handle);
    }

    /// The marked handles, for the tessellation pipelines (wire stamping)
    /// and the history channels.
    pub fn handles(&self) -> &FxHashSet<Handle> {
        &self.handles
    }

    /// True when nothing is designated.
    pub fn is_empty(&self) -> bool {
        self.handles.is_empty()
    }

    /// Drop entries whose entities no longer exist. The undo/redo channels
    /// model the exact designation state, so this is only a defensive sweep
    /// after history replay (an entity the chosen delta side removed must
    /// never stay designated through a stale entry).
    pub fn retain_present(&mut self, document: &document::Document) {
        self.handles
            .retain(|handle| document.get_entity(*handle).is_some());
    }
}
