//! Raster images' shared definitions in the drawing's object table.

use crate::*;

impl Session {
    /// Register a new image's shared definition and exclusively owned reactor.
    pub fn ensure_image_definition(&mut self, entity: &mut EntityType) {
        let EntityType::RasterImage(img) = entity else {
            return;
        };
        use document::objects::{Dictionary, ImageDefinition, ImageDefinitionReactor, ObjectType};
        let existing = img
            .definition_handle
            .filter(|h| {
                matches!(
                    self.document.objects.get(h),
                    Some(ObjectType::ImageDefinition(_))
                )
            })
            .or_else(|| {
                self.document
                    .objects
                    .iter()
                    .find_map(|(h, object)| match object {
                        ObjectType::ImageDefinition(def)
                            if def.file_name.eq_ignore_ascii_case(&img.file_path) =>
                        {
                            Some(*h)
                        }
                        _ => None,
                    })
            });
        let def_handle = existing.unwrap_or_else(|| self.document.allocate_handle());
        let root = self.document.header.named_objects_dict_handle;
        let dictionary = match self.document.objects.get(&root) {
            Some(ObjectType::Dictionary(entries)) => entries.get("ACAD_IMAGE_DICT").filter(|h| {
                matches!(
                    self.document.objects.get(h),
                    Some(ObjectType::Dictionary(_))
                )
            }),
            _ => None,
        };
        // First-touch object images cover both new objects and shared mutations.
        if self.is_recording_undo() {
            for h in [Some(root), dictionary, Some(def_handle)]
                .into_iter()
                .flatten()
            {
                let before = self.document.objects.get(&h).cloned();
                self.record_undo_object_before(h, before);
            }
        }
        let owner = dictionary.unwrap_or_else(|| {
            let h = self.document.allocate_handle();
            self.record_undo_object_before(h, None);
            let mut entries = Dictionary::new();
            entries.handle = h;
            entries.owner = root;
            self.document
                .objects
                .insert(h, ObjectType::Dictionary(entries));
            if let Some(ObjectType::Dictionary(entries)) = self.document.objects.get_mut(&root) {
                entries.add_entry("ACAD_IMAGE_DICT", h);
            }
            h
        });
        if let Some(ObjectType::Dictionary(entries)) = self.document.objects.get_mut(&owner) {
            if !entries.entries.iter().any(|(_, h)| *h == def_handle) {
                let stem = std::path::Path::new(&img.file_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("IMAGE");
                let mut key = stem.to_owned();
                let mut suffix = 1;
                while entries.get(&key).is_some() {
                    suffix += 1;
                    key = format!("{stem}_{suffix}");
                }
                entries.add_entry(key, def_handle);
            }
        }
        if existing.is_none() {
            let mut def = ImageDefinition::with_dimensions(
                &img.file_path,
                img.size.x as u32,
                img.size.y as u32,
            );
            def.handle = def_handle;
            def.is_loaded = true;
            self.document
                .objects
                .insert(def_handle, ObjectType::ImageDefinition(def));
        }
        // An image that already owns a live reactor (re-added or moved into a
        // block under its own handle) keeps it.
        if let Some(own) = img.definition_reactor_handle.filter(|h| {
            !img.common.handle.is_null()
                && matches!(self.document.objects.get(h),
                    Some(ObjectType::ImageDefinitionReactor(r)) if r.owner == img.common.handle)
        }) {
            if let Some(ObjectType::ImageDefinition(def)) =
                self.document.objects.get_mut(&def_handle)
            {
                def.owner = owner;
                for h in [owner, own] {
                    if !def.reactors.contains(&h) {
                        def.reactors.push(h);
                    }
                }
            }
            img.definition_handle = Some(def_handle);
            return;
        }
        // Reserve the image's real handle before making its reactor. Copies
        // arrive with a NULL handle and must never reuse the source's reactor.
        if img.common.handle.is_null() {
            img.common.handle = self.document.allocate_handle();
        }
        let reactor_handle = self.document.allocate_handle();
        self.record_undo_object_before(reactor_handle, None);
        let mut reactor = ImageDefinitionReactor::new(img.common.handle);
        reactor.handle = reactor_handle;
        reactor.owner = img.common.handle;
        self.document
            .objects
            .insert(reactor_handle, ObjectType::ImageDefinitionReactor(reactor));
        if let Some(ObjectType::ImageDefinition(def)) = self.document.objects.get_mut(&def_handle) {
            def.owner = owner;
            if !def.reactors.contains(&owner) {
                def.reactors.push(owner);
            }
            def.reactors.push(reactor_handle);
        }
        img.definition_handle = Some(def_handle);
        img.definition_reactor_handle = Some(reactor_handle);
    }
}
