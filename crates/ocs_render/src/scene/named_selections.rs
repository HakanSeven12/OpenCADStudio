// Selection sets saved by name in the drawing (NAMEDSEL).

use super::*;
use document::objects::{Dictionary, XRecord, XRecordEntry, XRecordValue};

/// The dictionary under the root dictionary that holds the sets: one XRecord
/// for each set, keyed by its name, with a handle entry for each member.
pub const NAMED_SELECTIONS_DICTIONARY: &str = "OCS_NAMED_SELECTIONS";
/// The group code of a member: a soft pointer, which neither owns the
/// object nor keeps it from being erased.
const MEMBER_CODE: i32 = 330;

/// Whether a pick can reach a member of a set now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    Erased,
    OtherSpace,
    Unpickable,
    Selectable,
}

/// What the session's object isolation does to a saved set: its members are
/// all hidden (HIDEOBJECTS), or the isolation keeps only its members.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NamedSelectionVisibility {
    #[default]
    Shown,
    Hidden,
    Isolated,
}

/// What a recall of a set can select now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedSelectionRecall {
    /// The name as it was saved.
    pub name: String,
    /// The members that exist, are in the current space, and a pick can
    /// reach.
    pub selectable: Vec<Handle>,
    pub erased: usize,
    pub other_space: usize,
    /// Members that are hidden (layer off or frozen, object invisible or
    /// hidden), or on a locked layer while PICKLOCKED is off.
    pub unpickable: usize,
}

impl Scene {
    fn named_selections_dictionary_handle(&self) -> Option<Handle> {
        let root = self.session.document.header.named_objects_dict_handle;
        let Some(ObjectType::Dictionary(root)) = self.session.document.objects.get(&root) else {
            return None;
        };
        let handle = root.get(NAMED_SELECTIONS_DICTIONARY)?;
        matches!(
            self.session.document.objects.get(&handle),
            Some(ObjectType::Dictionary(_))
        )
        .then_some(handle)
    }

    fn named_selections_dictionary(&self) -> Option<&Dictionary> {
        match self
            .session.document
            .objects
            .get(&self.named_selections_dictionary_handle()?)
        {
            Some(ObjectType::Dictionary(dictionary)) => Some(dictionary),
            _ => None,
        }
    }

    /// The saved name and the record of a set, found by name without case.
    fn named_selection_entry(&self, name: &str) -> Option<(String, Handle)> {
        self.named_selections_dictionary()?
            .iter()
            .find(|(key, handle)| {
                key.eq_ignore_ascii_case(name)
                    && matches!(
                        self.session.document.objects.get(handle),
                        Some(ObjectType::XRecord(_))
                    )
            })
            .map(|(key, handle)| (key.to_string(), handle))
    }

    fn named_selection_members(&self, record: Handle) -> Vec<Handle> {
        match self.session.document.objects.get(&record) {
            Some(ObjectType::XRecord(record)) => record
                .entries
                .iter()
                .filter_map(|entry| match entry.value {
                    XRecordValue::Handle(handle) => Some(handle),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Record an object for undo before its first change.
    fn record_named_selection_object(&mut self, handle: Handle) {
        if self.session.is_recording_undo() {
            let before = self.session.document.objects.get(&handle).cloned();
            self.session.record_undo_object_before(handle, before);
        }
    }

    /// Every set, sorted by name without case, with its saved members.
    pub fn named_selections(&self) -> Vec<(String, Vec<Handle>)> {
        let Some(dictionary) = self.named_selections_dictionary() else {
            return Vec::new();
        };
        let mut sets: Vec<(String, Vec<Handle>)> = dictionary
            .iter()
            .filter(|(_, handle)| {
                matches!(
                    self.session.document.objects.get(handle),
                    Some(ObjectType::XRecord(_))
                )
            })
            .map(|(name, handle)| (name.to_string(), self.named_selection_members(handle)))
            .collect();
        sets.sort_by_key(|(name, _)| name.to_lowercase());
        sets
    }

    /// Whether a set has `name` (without case), with no members read.
    pub fn has_named_selection(&self, name: &str) -> bool {
        self.named_selection_entry(name).is_some()
    }

    /// The names of the saved sets, sorted without case, with no members read.
    pub fn named_selection_names(&self) -> Vec<String> {
        let Some(dictionary) = self.named_selections_dictionary() else {
            return Vec::new();
        };
        let mut names: Vec<String> = dictionary
            .iter()
            .filter(|(_, handle)| {
                matches!(
                    self.session.document.objects.get(handle),
                    Some(ObjectType::XRecord(_))
                )
            })
            .map(|(name, _)| name.to_string())
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        names
    }

    /// One set by name without case: its saved name and members.
    pub fn named_selection(&self, name: &str) -> Option<(String, Vec<Handle>)> {
        let (name, record) = self.named_selection_entry(name)?;
        Some((name, self.named_selection_members(record)))
    }

    fn ensure_named_selections_dictionary(&mut self) -> Handle {
        if let Some(handle) = self.named_selections_dictionary_handle() {
            return handle;
        }
        let root = self.session.document.header.named_objects_dict_handle;
        let handle = self.session.document.allocate_handle();
        self.record_named_selection_object(root);
        self.record_named_selection_object(handle);
        let mut dictionary = Dictionary::new();
        dictionary.handle = handle;
        dictionary.owner = root;
        self.session.document
            .objects
            .insert(handle, ObjectType::Dictionary(dictionary));
        if let Some(ObjectType::Dictionary(root)) = self.session.document.objects.get_mut(&root) {
            root.add_entry(NAMED_SELECTIONS_DICTIONARY, handle);
        }
        handle
    }

    /// Save a set under `name`, keeping the handles of objects that are in
    /// the drawing now, once each and in order. A set saved under the same
    /// name (without case) is replaced and keeps its saved name. Returns
    /// whether a set was replaced.
    pub fn save_named_selection(&mut self, name: &str, handles: &[Handle]) -> bool {
        let mut seen = HashSet::with_capacity_and_hasher(handles.len(), Default::default());
        let members: Vec<Handle> = handles
            .iter()
            .copied()
            .filter(|&handle| self.session.document.get_entity(handle).is_some() && seen.insert(handle))
            .collect();
        let dictionary = self.ensure_named_selections_dictionary();
        let existing = self.named_selection_entry(name);
        let replaced = existing.is_some();
        let (name, handle) = existing.unwrap_or_else(|| {
            let handle = self.session.document.allocate_handle();
            self.record_named_selection_object(dictionary);
            if let Some(ObjectType::Dictionary(dictionary)) =
                self.session.document.objects.get_mut(&dictionary)
            {
                dictionary.add_entry(name, handle);
            }
            (name.to_string(), handle)
        });
        self.write_named_selection_record(dictionary, handle, name, members);
        replaced
    }

    /// Write the record of a set with its members, recorded for undo.
    fn write_named_selection_record(
        &mut self,
        dictionary: Handle,
        handle: Handle,
        name: String,
        members: Vec<Handle>,
    ) {
        self.record_named_selection_object(handle);
        let mut record = XRecord::named(name);
        record.handle = handle;
        record.owner = dictionary;
        // `XRecord::add_handle` rebuilds the reference list after each
        // handle, which is quadratic in the members: push all, then
        // rebuild it once.
        record.entries.extend(
            members
                .into_iter()
                .map(|member| XRecordEntry::handle(MEMBER_CODE, member)),
        );
        record.entries_complete = true;
        record.synchronize_object_references();
        self.session.document
            .objects
            .insert(handle, ObjectType::XRecord(record));
        self.bump_named_selections_epoch();
    }

    /// Add to a set the objects that are in the drawing and not members
    /// yet, once each, after the old members. Returns `None` when no set
    /// has that name (without case), else how many members were added; the
    /// set is written only when that is more than 0.
    pub fn add_to_named_selection(&mut self, name: &str, handles: &[Handle]) -> Option<usize> {
        let (name, record) = self.named_selection_entry(name)?;
        let mut members = self.named_selection_members(record);
        let old = members.len();
        let mut seen: HashSet<Handle> = members.iter().copied().collect();
        members.extend(
            handles.iter().copied().filter(|&handle| {
                self.session.document.get_entity(handle).is_some() && seen.insert(handle)
            }),
        );
        let added = members.len() - old;
        if added > 0 {
            let dictionary = self.named_selections_dictionary_handle()?;
            self.write_named_selection_record(dictionary, record, name, members);
        }
        Some(added)
    }

    /// Remove objects from a set; the other members keep their order, and a
    /// set with no members stays. Returns `None` when no set has that name
    /// (without case), else how many members were removed; the set is
    /// written only when that is more than 0.
    pub fn remove_from_named_selection(&mut self, name: &str, handles: &[Handle]) -> Option<usize> {
        let (name, record) = self.named_selection_entry(name)?;
        let mut members = self.named_selection_members(record);
        let old = members.len();
        let gone: HashSet<Handle> = handles.iter().copied().collect();
        members.retain(|member| !gone.contains(member));
        let removed = old - members.len();
        if removed > 0 {
            let dictionary = self.named_selections_dictionary_handle()?;
            self.write_named_selection_record(dictionary, record, name, members);
        }
        Some(removed)
    }

    /// Rename a set. The caller checks that `new` names no other set.
    /// Returns `false` when no set is named `old`.
    pub fn rename_named_selection(&mut self, old: &str, new: &str) -> bool {
        let (Some((key, record)), Some(dictionary)) = (
            self.named_selection_entry(old),
            self.named_selections_dictionary_handle(),
        ) else {
            return false;
        };
        self.record_named_selection_object(dictionary);
        self.record_named_selection_object(record);
        if let Some(ObjectType::Dictionary(dictionary)) = self.session.document.objects.get_mut(&dictionary)
        {
            dictionary.remove(&key);
            dictionary.add_entry(new, record);
        }
        if let Some(ObjectType::XRecord(record)) = self.session.document.objects.get_mut(&record) {
            record.name = new.to_string();
        }
        self.bump_named_selections_epoch();
        true
    }

    /// Delete a set; the dictionary goes with its last set. Returns `false`
    /// when no set is named `name`.
    pub fn delete_named_selection(&mut self, name: &str) -> bool {
        let (Some((key, record)), Some(dictionary)) = (
            self.named_selection_entry(name),
            self.named_selections_dictionary_handle(),
        ) else {
            return false;
        };
        self.record_named_selection_object(dictionary);
        self.record_named_selection_object(record);
        self.session.document.objects.remove(&record);
        let empty = match self.session.document.objects.get_mut(&dictionary) {
            Some(ObjectType::Dictionary(dictionary)) => {
                dictionary.remove(&key);
                dictionary.is_empty()
            }
            _ => false,
        };
        if empty {
            let root = self.session.document.header.named_objects_dict_handle;
            self.record_named_selection_object(root);
            if let Some(ObjectType::Dictionary(root)) = self.session.document.objects.get_mut(&root) {
                root.remove(NAMED_SELECTIONS_DICTIONARY);
            }
            self.session.document.objects.remove(&dictionary);
        }
        self.bump_named_selections_epoch();
        true
    }

    /// The members of set `name` that exist in the current space.
    pub fn named_selection_members_here(&self, name: &str) -> Vec<Handle> {
        let Some((_, members)) = self.named_selection(name) else {
            return Vec::new();
        };
        let space = self.interaction_block_handle();
        members
            .into_iter()
            .filter(|&handle| {
                !matches!(
                    self.member_reach(handle, space),
                    Reach::Erased | Reach::OtherSpace
                )
            })
            .collect()
    }

    /// Whether set `name` is hidden or isolated now, from the session's
    /// object isolation; `Shown` for an unknown set.
    pub fn named_selection_visibility(&self, name: &str) -> NamedSelectionVisibility {
        let isolation = &self.session.visibility.object_isolation;
        if let Some(keep) = isolation.keep.as_ref() {
            let Some((_, members)) = self.named_selection(name) else {
                return NamedSelectionVisibility::Shown;
            };
            let members: HashSet<Handle> = members.into_iter().collect();
            return if !keep.is_empty() && keep.iter().all(|handle| members.contains(handle)) {
                NamedSelectionVisibility::Isolated
            } else {
                NamedSelectionVisibility::Shown
            };
        }
        // Hidden: Hide has nothing left to hide and Unhide something to show.
        // A member Hide cannot reach (its layer is off, frozen or locked with
        // PICKLOCKED off, or it is invisible) does not keep the set shown.
        // The reveal of "Show hidden and locked" is left out.
        let pick_locked = self.display_settings.pick_locked;
        let out_of_reach = |handle: Handle| {
            self.state_hides(handle)
                || (!pick_locked
                    && self
                        .session
                        .document
                        .get_entity(handle)
                        .is_some_and(|entity| {
                            self.session
                                .document
                                .layers
                                .get(&entity.common().layer)
                                .is_some_and(|layer| layer.is_locked())
                        }))
        };
        let here = self.named_selection_members_here(name);
        if here.iter().any(|handle| isolation.hides(*handle))
            && here.iter().all(|&handle| out_of_reach(handle))
        {
            NamedSelectionVisibility::Hidden
        } else {
            NamedSelectionVisibility::Shown
        }
    }

    /// The members of a set that a recall selects in the current space, and
    /// how many it leaves out because they are erased, in another space, or
    /// out of reach of a pick.
    pub fn named_selection_recall(&self, name: &str) -> Option<NamedSelectionRecall> {
        let (name, members) = self.named_selection(name)?;
        let space = self.interaction_block_handle();
        let mut recall = NamedSelectionRecall {
            name,
            selectable: Vec::new(),
            erased: 0,
            other_space: 0,
            unpickable: 0,
        };
        for handle in members {
            match self.member_reach(handle, space) {
                Reach::Erased => recall.erased += 1,
                Reach::OtherSpace => recall.other_space += 1,
                Reach::Unpickable => recall.unpickable += 1,
                Reach::Selectable => recall.selectable.push(handle),
            }
        }
        Some(recall)
    }

    /// Whether a pick can reach member `handle` in `space` now, and why not.
    fn member_reach(&self, handle: Handle, space: Handle) -> Reach {
        let Some(entity) = self.session.document.get_entity(handle) else {
            return Reach::Erased;
        };
        let common = entity.common();
        if common.owner_handle != space && !common.owner_handle.is_null() {
            Reach::OtherSpace
        } else if self.entity_layer_hidden(handle, &common.layer)
            || self.display_entity_invisible(common)
            || self.entity_temporarily_hidden(handle)
            || (!self.display_settings.pick_locked && self.is_layer_locked(handle))
        {
            Reach::Unpickable
        } else {
            Reach::Selectable
        }
    }

    /// Every set, sorted by name without case, with the number of its
    /// members and of the members that a pick cannot reach now. One pass
    /// over the members of each set, each set read from its own record.
    pub fn named_selection_counts(&self) -> Vec<(String, usize, usize)> {
        let Some(dictionary) = self.named_selections_dictionary() else {
            return Vec::new();
        };
        let space = self.interaction_block_handle();
        let mut counts: Vec<(String, usize, usize)> = dictionary
            .iter()
            .filter(|(_, record)| {
                matches!(
                    self.session.document.objects.get(record),
                    Some(ObjectType::XRecord(_))
                )
            })
            .map(|(name, record)| {
                let members = self.named_selection_members(record);
                let out_of_reach = members
                    .iter()
                    .filter(|&&member| self.member_reach(member, space) != Reach::Selectable)
                    .count();
                (name.to_string(), members.len(), out_of_reach)
            })
            .collect();
        counts.sort_by_key(|(name, _, _)| name.to_lowercase());
        counts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::Line;
    use document::types::Vector3;

    fn lines(count: usize) -> (Scene, Vec<Handle>) {
        let mut scene = Scene::new();
        let handles = (0..count)
            .map(|row| {
                let y = row as f64 * 5.0;
                scene.add_entity(EntityType::Line(Line::from_points(
                    Vector3::new(0.0, y, 0.0),
                    Vector3::new(10.0, y, 0.0),
                )))
            })
            .collect();
        (scene, handles)
    }

    fn sets_dictionary(scene: &Scene) -> Option<Handle> {
        let root = scene.session.document.header.named_objects_dict_handle;
        match scene.session.document.objects.get(&root) {
            Some(ObjectType::Dictionary(root)) => root.get(NAMED_SELECTIONS_DICTIONARY),
            _ => None,
        }
    }

    #[test]
    fn a_saved_set_is_read_back_by_name_in_any_case() {
        let (mut scene, handles) = lines(2);
        scene.save_named_selection("FRAME", &handles);
        assert_eq!(
            scene.named_selection("frame"),
            Some(("FRAME".to_string(), handles.clone()))
        );
        assert!(sets_dictionary(&scene).is_some());
    }

    #[test]
    fn saving_under_a_used_name_replaces_the_set() {
        let (mut scene, handles) = lines(2);
        assert!(!scene.save_named_selection("A", &handles[..1]));
        assert!(scene.save_named_selection("a", &handles[1..]));
        assert_eq!(
            scene.named_selections(),
            vec![("A".to_string(), vec![handles[1]])]
        );
        let dictionary = sets_dictionary(&scene).unwrap();
        let Some(ObjectType::Dictionary(dictionary)) = scene.session.document.objects.get(&dictionary)
        else {
            panic!("the sets dictionary is a dictionary");
        };
        assert_eq!(dictionary.len(), 1);
        let xrecords = scene
            .session.document
            .objects
            .values()
            .filter(|object| matches!(object, ObjectType::XRecord(_)))
            .count();
        assert_eq!(xrecords, 1, "the replaced set's record is gone");
    }

    #[test]
    fn a_set_keeps_only_handles_of_objects_in_the_drawing() {
        let (mut scene, handles) = lines(1);
        let missing = scene.session.document.allocate_handle();
        scene.save_named_selection("A", &[handles[0], missing]);
        assert_eq!(scene.named_selection("A").unwrap().1, vec![handles[0]]);
    }

    #[test]
    fn rename_and_delete_change_only_that_set() {
        let (mut scene, handles) = lines(2);
        scene.save_named_selection("A", &handles[..1]);
        scene.save_named_selection("B", &handles[1..]);
        assert!(scene.rename_named_selection("a", "C"));
        assert!(scene.delete_named_selection("b"));
        assert!(!scene.delete_named_selection("ghost"));
        assert!(!scene.rename_named_selection("ghost", "D"));
        assert_eq!(
            scene.named_selections(),
            vec![("C".to_string(), vec![handles[0]])]
        );

        let dictionary = sets_dictionary(&scene).unwrap();
        assert!(scene.delete_named_selection("C"));
        assert_eq!(sets_dictionary(&scene), None);
        assert!(!scene.session.document.objects.contains_key(&dictionary));
    }

    #[test]
    fn the_sets_are_listed_by_name_without_case() {
        let (mut scene, handles) = lines(1);
        for name in ["beta", "Alpha", "GAMMA"] {
            scene.save_named_selection(name, &handles);
        }
        let names: Vec<String> = scene
            .named_selections()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["Alpha", "beta", "GAMMA"]);
    }

    #[test]
    fn recall_leaves_out_erased_and_other_space_members() {
        let (mut scene, handles) = lines(3);
        let paper = scene
            .session.document
            .block_records
            .get("*Paper_Space")
            .expect("a new drawing has a paper space")
            .handle;
        scene
            .session.document
            .get_entity_mut(handles[1])
            .unwrap()
            .common_mut()
            .owner_handle = paper;
        scene.save_named_selection("A", &handles);
        scene.erase_entities(&[handles[2]]);

        let recall = scene.named_selection_recall("a").unwrap();
        assert_eq!(recall.name, "A");
        assert_eq!(recall.selectable, vec![handles[0]]);
        assert_eq!(recall.erased, 1);
        assert_eq!(recall.other_space, 1);
        assert!(scene.named_selection_recall("ghost").is_none());
    }

    #[test]
    fn recall_leaves_out_hidden_and_locked_members() {
        let (mut scene, handles) = lines(5);
        let mut frozen = document::tables::Layer::new("FROZEN");
        frozen.flags.frozen = true;
        let _ = scene.session.document.layers.add(frozen);
        let mut locked = document::tables::Layer::new("LOCKED");
        locked.flags.locked = true;
        let _ = scene.session.document.layers.add(locked);
        for (index, layer) in [(1, "FROZEN"), (3, "LOCKED")] {
            let entity = scene.session.document.get_entity_mut(handles[index]).unwrap();
            entity.common_mut().layer = layer.to_string();
        }
        let entity = scene.session.document.get_entity_mut(handles[2]).unwrap();
        entity.common_mut().invisible = true;
        scene.select_entity(handles[4], false);
        scene.hide_selected();
        scene.session.deselect_all();
        scene.save_named_selection("A", &handles);

        let recall = scene.named_selection_recall("A").unwrap();
        assert_eq!(recall.selectable, vec![handles[0], handles[3]]);
        assert_eq!(recall.unpickable, 3);

        scene.display_settings.pick_locked = false;
        let recall = scene.named_selection_recall("A").unwrap();
        assert_eq!(recall.selectable, vec![handles[0]]);
        assert_eq!(recall.unpickable, 4);
    }

    #[test]
    fn add_puts_new_members_after_the_old_ones_once_each() {
        let (mut scene, handles) = lines(4);
        scene.save_named_selection("FRAME", &handles[..2]);
        let added = scene
            .add_to_named_selection("frame", &[handles[1], handles[2], handles[2], handles[3]]);
        assert_eq!(added, Some(2));
        assert_eq!(
            scene.named_selection("FRAME"),
            Some(("FRAME".to_string(), handles.clone()))
        );
    }

    #[test]
    fn add_and_remove_of_an_unknown_set_change_nothing() {
        let (mut scene, handles) = lines(1);
        assert_eq!(scene.add_to_named_selection("NOPE", &handles), None);
        assert_eq!(scene.remove_from_named_selection("NOPE", &handles), None);
        assert!(scene.named_selections().is_empty());
        assert!(sets_dictionary(&scene).is_none());
    }

    #[test]
    fn remove_keeps_the_order_of_the_members_that_stay() {
        let (mut scene, handles) = lines(4);
        let outside = scene.session.document.allocate_handle();
        scene.save_named_selection("FRAME", &handles);
        let removed =
            scene.remove_from_named_selection("FRAME", &[handles[2], handles[0], outside]);
        assert_eq!(removed, Some(2));
        assert_eq!(
            scene.named_selection("FRAME").unwrap().1,
            vec![handles[1], handles[3]]
        );
    }

    #[test]
    fn removing_every_member_leaves_an_empty_set() {
        let (mut scene, handles) = lines(4);
        scene.save_named_selection("FRAME", &handles);
        assert_eq!(
            scene.remove_from_named_selection("FRAME", &handles),
            Some(4)
        );
        assert_eq!(
            scene.named_selection("FRAME"),
            Some(("FRAME".to_string(), Vec::new()))
        );
    }

    #[test]
    fn add_ignores_objects_that_are_not_in_the_drawing() {
        let (mut scene, handles) = lines(2);
        scene.save_named_selection("FRAME", &handles[..1]);
        scene.erase_entities(&[handles[1]]);
        let missing = scene.session.document.allocate_handle();
        assert_eq!(
            scene.add_to_named_selection("FRAME", &[handles[1], missing]),
            Some(0)
        );
        assert_eq!(scene.named_selection("FRAME").unwrap().1, vec![handles[0]]);
    }

    #[test]
    fn a_save_keeps_each_object_once_in_its_first_place() {
        let (mut scene, handles) = lines(2);
        scene.save_named_selection("A", &[handles[1], handles[0], handles[1]]);
        assert_eq!(
            scene.named_selection("A").unwrap().1,
            vec![handles[1], handles[0]]
        );
    }

    #[test]
    fn a_set_record_lists_each_member_as_a_soft_pointer() {
        let (mut scene, handles) = lines(3);
        scene.save_named_selection("A", &handles);
        let _ = scene.add_to_named_selection("A", &handles[..1]);
        let record = scene.named_selection_entry("A").unwrap().1;
        let Some(ObjectType::XRecord(record)) = scene.session.document.objects.get(&record) else {
            panic!("the set has a record");
        };
        let references: Vec<(Handle, document::objects::ProxyReferenceKind)> = record
            .object_references
            .iter()
            .map(|reference| (reference.handle, reference.kind))
            .collect();
        let soft = document::objects::ProxyReferenceKind::SoftPointer;
        assert_eq!(
            references,
            handles
                .iter()
                .map(|&handle| (handle, soft))
                .collect::<Vec<_>>()
        );
        assert!(record.entries_complete);
    }

    #[test]
    fn each_change_of_a_set_moves_the_sets_epoch() {
        let (mut scene, handles) = lines(2);
        let mut last = scene.epochs.named_selections_epoch;
        let mut moved = |scene: &Scene, what: &str| {
            assert_ne!(scene.epochs.named_selections_epoch, last, "{what}");
            last = scene.epochs.named_selections_epoch;
        };
        scene.save_named_selection("A", &handles[..1]);
        moved(&scene, "save");
        let _ = scene.add_to_named_selection("A", &handles[1..]);
        moved(&scene, "add");
        let _ = scene.remove_from_named_selection("A", &handles[1..]);
        moved(&scene, "remove");
        scene.rename_named_selection("A", "B");
        moved(&scene, "rename");
        scene.delete_named_selection("B");
        moved(&scene, "delete");

        scene.save_named_selection("C", &handles);
        let epoch = scene.epochs.named_selections_epoch;
        let _ = scene.add_to_named_selection("C", &handles);
        let _ = scene.remove_from_named_selection("C", &[]);
        assert_eq!(
            scene.epochs.named_selections_epoch, epoch,
            "a change of nothing"
        );
    }

    #[test]
    fn the_counts_of_two_sets_whose_names_differ_only_in_case_are_their_own() {
        // A file written elsewhere can hold "A" and "a"; NAMEDSEL never makes both.
        let (mut scene, handles) = lines(3);
        scene.save_named_selection("A", &handles[..2]);
        let (_, record) = scene.named_selection_entry("A").unwrap();
        let Some(ObjectType::XRecord(mut copy)) =
            scene.session.document.objects.get(&record).cloned()
        else {
            panic!("a record");
        };
        let handle = scene.session.document.allocate_handle();
        copy.handle = handle;
        copy.name = "a".to_string();
        copy.entries.clear();
        copy.add_handle(MEMBER_CODE, handles[2]);
        let dictionary = copy.owner;
        scene
            .session
            .document
            .objects
            .insert(handle, ObjectType::XRecord(copy));
        if let Some(ObjectType::Dictionary(dictionary)) =
            scene.session.document.objects.get_mut(&dictionary)
        {
            dictionary.add_entry("a", handle);
        }
        let counts = scene.named_selection_counts();
        assert!(counts.contains(&("A".to_string(), 2, 0)), "{counts:?}");
        assert!(counts.contains(&("a".to_string(), 1, 0)), "{counts:?}");
    }

    fn hide(scene: &mut Scene, handles: &[Handle]) {
        scene.session.deselect_all();
        for &handle in handles {
            scene.select_entity(handle, false);
        }
        scene.hide_selected();
    }

    fn isolate(scene: &mut Scene, handles: &[Handle]) {
        scene.session.deselect_all();
        for &handle in handles {
            scene.select_entity(handle, false);
        }
        scene.isolate_selected();
    }

    #[test]
    fn a_set_whose_members_are_all_hidden_reads_hidden() {
        let (mut scene, h) = lines(3);
        scene.save_named_selection("A", &h[..2]);
        assert_eq!(
            scene.named_selection_visibility("A"),
            NamedSelectionVisibility::Shown
        );
        hide(&mut scene, &h[..2]);
        assert_eq!(
            scene.named_selection_visibility("a"),
            NamedSelectionVisibility::Hidden
        );
    }

    #[test]
    fn a_set_with_some_members_hidden_reads_shown() {
        let (mut scene, h) = lines(3);
        scene.save_named_selection("A", &h[..2]);
        hide(&mut scene, &h[..1]);
        assert_eq!(
            scene.named_selection_visibility("A"),
            NamedSelectionVisibility::Shown
        );
    }

    #[test]
    fn a_set_that_the_isolation_keeps_reads_isolated() {
        let (mut scene, h) = lines(3);
        scene.save_named_selection("A", &h[..2]);
        isolate(&mut scene, &h[..2]);
        assert_eq!(
            scene.named_selection_visibility("A"),
            NamedSelectionVisibility::Isolated
        );
    }

    #[test]
    fn an_isolation_that_keeps_other_objects_too_is_not_this_sets() {
        let (mut scene, h) = lines(3);
        scene.save_named_selection("A", &h[..2]);
        isolate(&mut scene, &h);
        assert_eq!(
            scene.named_selection_visibility("A"),
            NamedSelectionVisibility::Shown
        );
    }

    #[test]
    fn another_sets_isolation_leaves_this_set_shown() {
        let (mut scene, h) = lines(3);
        scene.save_named_selection("A", &h[..2]);
        scene.save_named_selection("B", &h[2..]);
        isolate(&mut scene, &h[..2]);
        assert!(
            scene.entity_temporarily_hidden(h[2]),
            "B's member is hidden by the isolation"
        );
        assert_eq!(
            scene.named_selection_visibility("B"),
            NamedSelectionVisibility::Shown
        );
    }

    #[test]
    fn erased_and_other_space_members_do_not_count() {
        let (mut scene, h) = lines(3);
        scene
            .session
            .document
            .add_layout("Sheet")
            .expect("unique layout");
        scene.set_current_layout("Sheet".to_string());
        let paper = scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        )));
        scene.set_current_layout("Model".to_string());
        scene.save_named_selection("A", &[h[0], h[1], h[2], paper]);
        scene.erase_entities(&[h[2]]);
        hide(&mut scene, &h[..2]);
        assert_eq!(
            scene.named_selection_visibility("A"),
            NamedSelectionVisibility::Hidden
        );
    }

    #[test]
    fn an_empty_or_unknown_set_reads_shown() {
        let (mut scene, h) = lines(1);
        scene.save_named_selection("A", &h);
        scene.remove_from_named_selection("A", &h);
        hide(&mut scene, &h);
        assert_eq!(
            scene.named_selection_visibility("A"),
            NamedSelectionVisibility::Shown
        );
        assert_eq!(
            scene.named_selection_visibility("GHOST"),
            NamedSelectionVisibility::Shown
        );
    }

    #[test]
    fn unhide_objects_shows_only_the_given_objects() {
        let (mut scene, h) = lines(3);
        hide(&mut scene, &h[..1]);
        hide(&mut scene, &h[1..2]);
        assert_eq!(scene.unhide_objects(&h[..1]), 1);
        assert!(!scene.entity_temporarily_hidden(h[0]));
        assert!(
            scene.entity_temporarily_hidden(h[1]),
            "the other hidden object stays hidden"
        );
        assert_eq!(scene.unhide_objects(&h[..1]), 0, "nothing left to show");
    }

    #[test]
    fn unhide_objects_redraws_the_shown_objects() {
        let (mut scene, h) = lines(2);
        let drawn = |scene: &Scene, handle: Handle| {
            scene
                .entity_wires()
                .iter()
                .any(|wire| Scene::handle_from_wire_name(&wire.name) == Some(handle))
        };
        assert!(drawn(&scene, h[0]));
        hide(&mut scene, &h);
        assert!(!drawn(&scene, h[0]));
        scene.unhide_objects(&h[..1]);
        assert!(drawn(&scene, h[0]), "drawn again");
        assert!(!drawn(&scene, h[1]), "still hidden");
    }

    #[test]
    fn unhide_objects_does_nothing_while_an_isolation_is_active() {
        let (mut scene, h) = lines(3);
        isolate(&mut scene, &h[..1]);
        assert_eq!(scene.unhide_objects(&h[1..2]), 0);
        assert!(scene.entity_temporarily_hidden(h[1]));
    }

    #[test]
    fn unhide_objects_takes_no_undo_step_and_leaves_the_drawing_unchanged() {
        let (mut scene, h) = lines(2);
        hide(&mut scene, &h);
        let before = scene.session.document.clone();
        scene.begin_undo_recording();
        assert_eq!(scene.unhide_objects(&h), 2);
        assert!(scene
            .session.take_undo_recording()
            .is_none_or(|recording| recording.is_empty()));
        assert_eq!(scene.session.document, before);
    }
}
