// Plugin draw order (API v81).

use ocs_plugin_api::host::DrawOrderPlacement;

use super::*;

impl HostSession<'_> {
    /// Put `handles` in front of, behind, above or under other entities of
    /// their space, as the draw order command does (API v81). Every refusal
    /// is decided before the undo scope is touched, so a failure changes
    /// nothing. Undo composition: a change inside a plugin-opened
    /// `push_undo` scope joins it; a scope-less call is one undo step of its
    /// own (see [`HostSession::ensure_xrecord_undo_scope`]).
    pub fn set_draw_order(
        &mut self,
        handles: &[Handle],
        placement: DrawOrderPlacement,
    ) -> Result<(), String> {
        if handles.is_empty() {
            return Ok(());
        }
        let (to_front, relative) = match &placement {
            DrawOrderPlacement::Front => (Some(true), None),
            DrawOrderPlacement::Back => (Some(false), None),
            DrawOrderPlacement::Above(references) => (None, Some((true, references.as_slice()))),
            DrawOrderPlacement::Under(references) => (None, Some((false, references.as_slice()))),
        };
        self.check_draw_order_space(handles)?;
        if let Some((_, references)) = relative {
            let references: Vec<Handle> = references
                .iter()
                .copied()
                .filter(|reference| !handles.contains(reference))
                .collect();
            if references.is_empty() {
                return Err("no reference entity to place the entities above or under".to_owned());
            }
            self.check_draw_order_space(&references)?;
        }
        let own_scope = self.ensure_xrecord_undo_scope("Draw Order");
        self.app
            .apply_draw_order(self.tab, handles, to_front, relative);
        self.publish_document_view();
        if own_scope {
            self.app.finish_pending_history(self.tab);
        }
        Ok(())
    }

    /// Refuse a handle that names no entity, or one outside the space the
    /// draw order is written for.
    fn check_draw_order_space(&self, handles: &[Handle]) -> Result<(), String> {
        let space = self.app.tabs[self.tab].scene.interaction_block_handle();
        for handle in handles {
            let Some(entity) = self.document().get_entity(*handle) else {
                return Err(format!("entity {handle:?} does not exist"));
            };
            let owner = entity.common().owner_handle;
            if owner != space && !owner.is_null() {
                return Err(format!("entity {handle:?} is not in the current space"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "draw_order_tests.rs"]
mod tests;
