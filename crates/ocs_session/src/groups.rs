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
        let dict_handle = self.document.header.acad_group_dict_handle;
        // The rename is part of whatever undo step is being recorded.
        if self.is_recording_undo() {
            let group_before = self.document.objects.get(&handle).cloned();
            self.record_undo_object_before(handle, group_before);
            let dict_before = self.document.objects.get(&dict_handle).cloned();
            self.record_undo_object_before(dict_handle, dict_before);
        }
        self.document
            .objects
            .insert(handle, ObjectType::Group(updated));
        if let Some(ObjectType::Dictionary(dict)) = self.document.objects.get_mut(&dict_handle) {
            if dict.remove(old_name).is_some() {
                dict.insert(new_name, handle);
            }
        }
        true
    }
}

impl Session {
    /// Returns the names of all groups that contain `handle`.
    pub fn group_names_for_entity(&self, handle: Handle) -> Vec<String> {
        self.groups()
            .filter(|g| g.contains(handle))
            .map(|g| g.name.clone())
            .collect()
    }

    /// How many selectable groups have a member among `handles`, under
    /// PICKSTYLE group selection (0 when it is off).
    pub fn selectable_groups_touching(&self, handles: &[Handle]) -> usize {
        if self.document.header.pick_style & 1 == 0 {
            return 0;
        }
        let wanted: HashSet<Handle> = handles.iter().copied().collect();
        self.groups()
            .filter(|group| group.selectable && group.entities.iter().any(|e| wanted.contains(e)))
            .count()
    }

    /// Partition selected entity handles into visual objects for operations
    /// such as edge alignment. A selectable CAD group is one object and must
    /// receive one shared transform; treating its member lines independently
    /// can collapse a rectangle or triangle onto its own edge.
    pub fn selected_object_units(&self, handles: &[Handle]) -> Vec<Vec<Handle>> {
        let selected: HashSet<Handle> = handles.iter().copied().collect();
        let mut claimed = HashSet::default();
        let mut units = Vec::new();
        for group in self.groups().filter(|group| group.selectable) {
            let members: Vec<_> = group
                .entities
                .iter()
                .copied()
                .filter(|handle| selected.contains(handle))
                .collect();
            if !members.is_empty()
                && members.iter().all(|handle| !claimed.contains(handle))
                && group
                    .entities
                    .iter()
                    .all(|handle| selected.contains(handle))
            {
                claimed.extend(members.iter().copied());
                units.push(members);
            }
        }
        units.extend(
            handles
                .iter()
                .copied()
                .filter(|handle| !claimed.contains(handle))
                .map(|handle| vec![handle]),
        );
        units
    }
}
