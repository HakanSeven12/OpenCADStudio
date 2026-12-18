//! Review notes in the scene: resolved notes draw dimmed, and neither draw
//! nor pick while the "Hide resolved notes" option is on.

use super::{ChangeKind, Scene};
use document::{EntityType, Handle};
use ocs_session::review_notes::{self as notes, NoteStatus};
use rustc_hash::FxHashSet;

impl Scene {
    /// Brings the resolved notes and the hide option up to date with the
    /// drawing, after an edit, an undo or an open. A drawing with no note
    /// block is answered without a look at its entities. Only the notes whose
    /// state changed are redrawn.
    pub fn refresh_review_notes(&mut self, hide_resolved: bool) {
        let resolved: FxHashSet<Handle> = match notes::note_block(&self.session.document) {
            None => FxHashSet::default(),
            Some((_, block)) => self
                .session
                .document
                .entities()
                .filter_map(|entity| match entity {
                    EntityType::Insert(insert)
                        if insert.block_name.eq_ignore_ascii_case(&block)
                            && notes::note_status(insert) == NoteStatus::Resolved =>
                    {
                        Some(insert.common.handle)
                    }
                    _ => None,
                })
                .collect(),
        };
        let visibility = &self.session.visibility;
        let hide_changed = visibility.hide_resolved_notes != hide_resolved;
        if resolved == visibility.resolved_notes && !hide_changed {
            return;
        }
        let changed: Vec<Handle> = if hide_changed {
            visibility
                .resolved_notes
                .union(&resolved)
                .copied()
                .collect()
        } else {
            visibility
                .resolved_notes
                .symmetric_difference(&resolved)
                .copied()
                .collect()
        };
        let was_hiding = visibility.hide_resolved_notes;
        let visibility = &mut self.session.visibility;
        visibility.resolved_notes = resolved;
        visibility.hide_resolved_notes = hide_resolved;
        // A note that is hidden now only leaves the drawing, as HIDEOBJECTS
        // does; a redraw of it would bring its wires back. The others redraw,
        // in their new colour.
        let (hidden, shown): (Vec<Handle>, Vec<Handle>) = changed
            .into_iter()
            .partition(|&handle| self.review_note_hidden(handle));
        if !hidden.is_empty() {
            // A note the user cannot see is not left selected for an edit.
            let selection = &mut self.session.selection_set;
            let before = selection.selected.len();
            selection.selected.retain(|handle| !hidden.contains(handle));
            selection
                .selected_order
                .retain(|handle| !hidden.contains(handle));
            if selection.selected.len() != before {
                self.session.bump_selection_set();
            }
            self.publish_object_visibility(hidden, true);
        }
        if !shown.is_empty() {
            if was_hiding || hide_changed {
                self.publish_object_visibility(shown.clone(), false);
            }
            let changes: Vec<(Handle, ChangeKind)> = shown
                .into_iter()
                .map(|handle| (handle, ChangeKind::Modified))
                .collect();
            self.bump_entities_restyled(&changes);
        }
    }

    /// Whether `handle` is a resolved note that the hide option leaves out.
    pub(super) fn review_note_hidden(&self, handle: Handle) -> bool {
        let visibility = &self.session.visibility;
        visibility.hide_resolved_notes && visibility.resolved_notes.contains(&handle)
    }
}
