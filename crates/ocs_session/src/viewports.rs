//! What `Session` answers and changes that moved from the scene's
//! `mspace.rs`: it reads and writes only the session.

use crate::*;


impl Session {
    /// Render mode of the active paper-space viewport, or `None` when no
    /// viewport is active (PSPACE / model layout).
    pub fn active_viewport_render_mode(&self) -> Option<document::entities::ViewportRenderMode> {
        let h = self.active_viewport?;
        match self.document.get_entity(h) {
            Some(document::EntityType::Viewport(vp)) => Some(vp.render_mode),
            _ => None,
        }
    }

    /// Set the active paper-space viewport's render mode. Returns `true`
    /// when a viewport was active and updated; `false` (no-op) otherwise,
    /// so the caller can fall back to the model-layout render mode.
    pub fn set_active_viewport_render_mode(
        &mut self,
        mode: document::entities::ViewportRenderMode,
    ) -> bool {
        let Some(h) = self.active_viewport else {
            return false;
        };
        if let Some(document::EntityType::Viewport(vp)) = self.document.get_entity_mut(h) {
            vp.render_mode = mode;
            true
        } else {
            false
        }
    }

    pub fn navigation_locked(&self) -> bool {
        self.active_viewport.is_some_and(|h| {
            !matches!(self.document.get_entity(h), Some(document::EntityType::Viewport(v)) if !v.status.locked)
        })
    }

    /// `true` when this viewport's contents are displayed (VP ON). The border
    /// layer's visibility deliberately does NOT matter: a viewport whose frame
    /// layer is off still shows its model content, so it still snaps.
    pub fn viewport_displays_content(&self, vp_handle: Handle) -> bool {
        matches!(
            self.document.get_entity(vp_handle),
            Some(EntityType::Viewport(vp)) if vp.is_on()
        )
    }
}
