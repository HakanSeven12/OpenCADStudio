//! What `Session` answers and changes that moved from the scene's
//! `block_visibility.rs`: it reads and writes only the session.

use crate::*;
use document::{Document, EntityType, Handle};

impl Session {
    pub fn repoint_representation(
        &mut self,
        insert: Handle,
        from: Handle,
        to: Handle,
        name: &str,
    ) {
        if let Some(EntityType::Insert(reference)) = self.document.get_entity_mut(insert) {
            reference.block_name = name.to_string();
        }
        if from == to {
            return;
        }
        for record in self.document.block_records.iter_mut() {
            if record.handle == from {
                record.insert_handles.retain(|handle| *handle != insert);
            } else if record.handle == to && !record.insert_handles.contains(&insert) {
                record.insert_handles.push(insert);
            }
        }
    }
}
