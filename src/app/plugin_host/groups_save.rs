// Named groups and save-as for plugins (API v43).

use super::validation::validated_symbol_name;
use super::*;

impl<'a> HostSession<'a> {
    /// The handles of `members` that are entities, or the first that is not.
    fn group_members(&self, members: &[Handle]) -> Result<Vec<Handle>, String> {
        let document = self.document();
        members
            .iter()
            .map(|handle| match document.get_entity(*handle) {
                Some(_) => Ok(*handle),
                None => Err(format!("{handle:?} is not an entity")),
            })
            .collect()
    }

    fn group_named(&self, name: &str) -> Option<&document::objects::Group> {
        self.app.tabs[self.tab]
            .scene
            .session
            .groups()
            .find(|group| group.name.eq_ignore_ascii_case(name))
    }

    /// `TableOperation::GroupCreate`.
    pub(super) fn group_create(
        &mut self,
        name: &str,
        members: &[Handle],
    ) -> Result<Handle, String> {
        // `*` asks for an unnamed group, which is given the next `*A<n>` name
        // (#5221).
        let unnamed = name.trim() == "*";
        let name = if unnamed {
            crate::app::helpers::next_group_auto_name(&self.app.tabs[self.tab].scene)
        } else {
            validated_symbol_name(name, "group name")?
        };
        if self.group_named(&name).is_some() {
            return Err(format!("a group named \"{name}\" already exists"));
        }
        let mut handles = self.group_members(members)?;
        let mut seen = std::collections::HashSet::new();
        handles.retain(|handle| seen.insert(*handle));
        self.push_undo("Group");
        let handle = self.app.tabs[self.tab].scene.create_group(name, handles);
        if let Some(document::objects::ObjectType::Group(group)) =
            self.app.tabs[self.tab].scene.session.document.objects.get_mut(&handle)
        {
            group.unnamed = unnamed;
        }
        self.finish_group_change();
        Ok(handle)
    }

    /// `TableOperation::GroupAppend`.
    pub(super) fn group_append(
        &mut self,
        name: &str,
        members: &[Handle],
    ) -> Result<Handle, String> {
        let group = self
            .group_named(name.trim())
            .ok_or_else(|| format!("no group named \"{}\"", name.trim()))?;
        let (group_handle, group_name) = (group.handle, group.name.clone());
        let mut present: std::collections::HashSet<Handle> =
            group.entities.iter().copied().collect();
        let new: Vec<Handle> = self
            .group_members(members)?
            .into_iter()
            .filter(|handle| present.insert(*handle))
            .collect();
        if new.is_empty() {
            return Ok(group_handle);
        }
        self.push_undo("Group Add");
        for handle in new {
            self.app.tabs[self.tab]
                .scene
                .add_entity_to_group_named(&group_name, handle);
        }
        self.finish_group_change();
        Ok(group_handle)
    }

    /// `TableOperation::GroupRemove`.
    pub(super) fn group_remove(
        &mut self,
        name: &str,
        members: &[Handle],
    ) -> Result<Handle, String> {
        let group = self
            .group_named(name.trim())
            .ok_or_else(|| format!("no group named \"{}\"", name.trim()))?;
        let (group_handle, group_name) = (group.handle, group.name.clone());
        let present: std::collections::HashSet<Handle> =
            group.entities.iter().copied().collect();
        if let Some(stranger) = members.iter().find(|handle| !present.contains(handle)) {
            return Err(format!("{stranger:?} is not in group \"{group_name}\""));
        }
        if members.is_empty() {
            return Ok(group_handle);
        }
        self.push_undo("Group Remove");
        for handle in members {
            self.app.tabs[self.tab]
                .scene
                .remove_entity_from_group_named(&group_name, *handle);
        }
        self.finish_group_change();
        Ok(group_handle)
    }

    /// `TableOperation::GroupDelete`.
    pub(super) fn group_delete(&mut self, name: &str) -> Result<Handle, String> {
        let group_handle = self
            .group_named(name.trim())
            .map(|group| group.handle)
            .ok_or_else(|| format!("no group named \"{}\"", name.trim()))?;
        self.push_undo("Group Delete");
        self.app.tabs[self.tab].scene.delete_group_named(name.trim());
        self.finish_group_change();
        Ok(group_handle)
    }

    /// `TableOperation::GroupRename`.
    pub(super) fn group_rename(&mut self, name: &str, new_name: &str) -> Result<Handle, String> {
        let group_handle = self
            .group_named(name.trim())
            .map(|group| group.handle)
            .ok_or_else(|| format!("no group named \"{}\"", name.trim()))?;
        let new_name = validated_symbol_name(new_name, "group name")?;
        if self
            .group_named(&new_name)
            .is_some_and(|group| group.handle != group_handle)
        {
            return Err(format!("a group named \"{new_name}\" already exists"));
        }
        self.push_undo("Group Rename");
        let scene = &mut self.app.tabs[self.tab].scene;
        scene.session.rename_group_named(name.trim(), &new_name);
        if let Some(document::objects::ObjectType::Group(group)) =
            scene.session.document.objects.get_mut(&group_handle)
        {
            group.unnamed = false;
        }
        scene.bump_groups_epoch();
        self.finish_group_change();
        Ok(group_handle)
    }

    fn finish_group_change(&mut self) {
        self.app.tabs[self.tab].dirty = true;
        self.publish_document_view();
    }

    /// `TableOperation::DrawingSaveAs`: SAVEAS without its prompts.
    pub(super) fn drawing_save_as(&mut self, path: &str) -> Result<Handle, String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut path = std::path::PathBuf::from(path.trim().trim_matches('"'));
            if path.as_os_str().is_empty() {
                return Err("no file name".to_owned());
            }
            // Like SAVEAS with the default type: a name without extension is a DWG.
            if path.extension().is_none() {
                path.set_extension("dwg");
            }
            let version = self.app.tabs[self.tab].scene.session.document.version;
            self.save_drawing_at(path, version).map(|()| Handle::NULL)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            Err("saving is not available here".to_owned())
        }
    }

    /// Writes the drawing to `path`; its tab is that file from then on.
    pub(super) fn save_drawing_at(&mut self, path: std::path::PathBuf, version: document::DxfVersion) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.app.save_tab_unattended(self.tab, path, version, true).map_err(|error| error.to_string())?;
            self.publish_document_view();
            Ok(())
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (path, version);
            Err("saving is not available here".to_owned())
        }
    }
}
