//! FOLLOWLINE's edits: make a line that follows another one, give it another
//! source, or let it go.
use super::*;
use crate::command::result::FollowLineEdit;
use crate::entities::follow_line as relation;
use crate::scene::follow_line::{line_at, relation_to};
use document::{Document, EntityType, Handle};
use glam::DVec3;

/// The handles the objects of `chain` have in the external drawings they come
/// from, as [`relation_to`] asks for them.
fn reference_handles(doc: &Document, chain: &[Handle]) -> Vec<(Handle, Option<Option<Handle>>)> {
    let mut reference: Option<rustc_hash::FxHashMap<Handle, Handle>> = None;
    let mut nested = false;
    chain
        .iter()
        .skip(1)
        .map(|&object| {
            let block = doc
                .get_entity(object)
                .map(|entity| entity.common().owner_handle)
                .and_then(|owner| doc.block_records.iter().find(|record| record.handle == owner));
            if let Some(record) = block.filter(|record| {
                record.flags.is_xref || record.flags.is_xref_overlay || !record.xref_path.is_empty()
            }) {
                // The objects of a reference inside a reference get new
                // handles at each load.
                nested |= reference.is_some();
                reference.get_or_insert_with(|| {
                    crate::io::xref::source_handles(doc, record.handle).unwrap_or_default()
                });
            }
            let handle = reference
                .as_ref()
                .map(|handles| handles.get(&object).copied().filter(|_| !nested));
            (object, handle)
        })
        .collect()
}

impl OpenCADStudio {
    pub(in crate::app) fn handle_follow_line(&mut self, edit: FollowLineEdit) -> Option<Task<Message>> {
        let i = self.active_tab;
        let relation = |app: &Self, source: (Handle, DVec3), distance: f64, side: DVec3| {
            let doc = &app.tabs[i].scene.session.document;
            let chain = line_at(doc, source.0, source.1)?;
            let handles = reference_handles(doc, &chain);
            relation_to(doc, &chain, distance, side, |object| {
                handles.iter().find(|(handle, _)| *handle == object).and_then(|(_, handle)| *handle)
            })
        };
        match edit {
            FollowLineEdit::Create { distance, source, side } => {
                let Some(follow) = relation(self, source, distance, side) else {
                    self.command_line.push_error(&crate::tr!("follow-line", "no-line"));
                    return None;
                };
                let mut line = document::Line::from_points(follow.start, follow.end);
                let mut record = document::xdata::ExtendedDataRecord::new(relation::APP);
                record.values = follow.values();
                line.common.extended_data.add_record(record);
                return self.handle_commit_entity(EntityType::Line(line), false);
            }
            FollowLineEdit::Rebind { line, source } => {
                if self.reject_locked_edit(i, line) {
                    return Some(Task::none());
                }
                let doc = &self.tabs[i].scene.session.document;
                let (Some(old), Some(EntityType::Line(now))) =
                    (relation::of(doc, line), doc.get_entity(line))
                else {
                    return None;
                };
                let middle = (now.start + now.end) * 0.5;
                let side = DVec3::new(middle.x, middle.y, middle.z);
                let follow = relation(self, source, old.offset.abs(), side)
                    .filter(|follow| !self.follows(i, follow.root, line));
                let Some(follow) = follow else {
                    self.command_line.push_error(&crate::tr!("follow-line", "no-line"));
                    return None;
                };
                self.push_undo_snapshot(i, "FOLLOWLINE");
                let doc = &mut self.tabs[i].scene.session.document;
                relation::set(doc, line, Some(&follow));
                if let Some(EntityType::Line(now)) = doc.get_entity_mut(line) {
                    (now.start, now.end) = (follow.start, follow.end);
                }
                self.follow_line_changed(i, line);
            }
            FollowLineEdit::Detach(line) => {
                if self.reject_locked_edit(i, line) {
                    return Some(Task::none());
                }
                self.push_undo_snapshot(i, "FOLLOWLINE");
                relation::set(&mut self.tabs[i].scene.session.document, line, None);
                self.follow_line_changed(i, line);
                self.command_line.push_output(&crate::tr!("follow-line", "ended", count = 1));
            }
        }
        if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|command| command.prompt()) {
            self.command_line.push_info(&prompt);
        }
        None
    }

    /// Whether `line` is `target`, or follows it over any number of lines.
    fn follows(&self, i: usize, line: Handle, target: Handle) -> bool {
        let doc = &self.tabs[i].scene.session.document;
        let mut seen = std::collections::HashSet::new();
        let mut at = Some(line);
        while let Some(handle) = at.filter(|handle| seen.insert(*handle)) {
            if handle == target {
                return true;
            }
            at = relation::of(doc, handle).map(|follow| follow.root);
        }
        false
    }

    fn follow_line_changed(&mut self, i: usize, line: Handle) {
        self.tabs[i].scene.bump_entities(&[(line, crate::scene::ChangeKind::Modified)]);
        self.tabs[i].dirty = true;
        self.refresh_properties();
    }
}
