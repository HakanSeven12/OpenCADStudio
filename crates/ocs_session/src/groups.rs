//! What `Session` answers and changes that moved from the scene's
//! `group_layer.rs`: it reads and writes only the session.

use crate::*;


impl Session {
    pub fn groups(&self) -> impl Iterator<Item = &document::objects::Group> {
        self.document.objects.values().filter_map(|obj| match obj {
            ObjectType::Group(g) => Some(g),
            _ => None,
        })
    }

    /// Rename a group by its current name. The group dictionary keeps one
    /// entry per group, keyed by name, so the entry moves with the rename.
    pub fn rename_group_named(&mut self, old_name: &str, new_name: &str) -> bool {
        let Some(group) = self
            .groups()
            .find(|g| g.name.eq_ignore_ascii_case(old_name))
        else {
            return false;
        };
        let handle = group.handle;
        let mut updated = group.clone();
        updated.name = new_name.to_string();
        self.document
            .objects
            .insert(handle, ObjectType::Group(updated));
        let dict_handle = self.document.header.acad_group_dict_handle;
        if let Some(ObjectType::Dictionary(dict)) = self.document.objects.get_mut(&dict_handle) {
            if dict.remove(old_name).is_some() {
                dict.insert(new_name, handle);
            }
        }
        true
    }
}
