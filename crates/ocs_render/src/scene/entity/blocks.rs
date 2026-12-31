//! Making, redefining and showing block definitions.

use super::*;

#[derive(Debug, Clone)]
pub struct CreateBlockOptions {
    pub name: String,
    pub handles: Vec<Handle>,
    pub base_point: glam::DVec3,
    pub world_to_block: document::types::Transform,
    pub block_to_world: document::types::Transform,
    pub mode: BlockObjectMode,
    pub annotative: bool,
    pub match_orientation: bool,
    pub scale_uniformly: bool,
    pub allow_exploding: bool,
    pub unit: i16,
    pub description: String,
    pub hyperlink_url: String,
    pub hyperlink_desc: String,
    pub redefine: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BlockObjectMode {
    Retain,
    #[default]
    Convert,
    Delete,
}

/// `size` × `size` bottom-up BGRA pixels of `wires` seen from above: white
/// strokes on the dark preview background, fitted with a one-pixel margin.
/// `None` when nothing in `wires` is drawable.
pub fn wire_thumbnail_bgra(wires: &[WireModel], size: usize) -> Option<Vec<[u8; 4]>> {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for wire in wires {
        for p in &wire.points {
            if p[0].is_finite() && p[1].is_finite() {
                lo = [lo[0].min(p[0] as f64), lo[1].min(p[1] as f64)];
                hi = [hi[0].max(p[0] as f64), hi[1].max(p[1] as f64)];
            }
        }
    }
    if !lo[0].is_finite() {
        return None;
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
    let scale = (size as f64 - 3.0) / span;
    let offset = [
        (size as f64 - (hi[0] - lo[0]) * scale) / 2.0,
        (size as f64 - (hi[1] - lo[1]) * scale) / 2.0,
    ];
    let to_px = |p: &[f32; 3]| {
        (
            ((p[0] as f64 - lo[0]) * scale + offset[0]).floor() as i64,
            ((p[1] as f64 - lo[1]) * scale + offset[1]).floor() as i64,
        )
    };
    // Bottom-up rows of BGRA pixels.
    let mut pixels = vec![[0x30u8, 0x28, 0x21, 0xFF]; size * size];
    let mut plot = |x: i64, y: i64| {
        if (0..size as i64).contains(&x) && (0..size as i64).contains(&y) {
            pixels[y as usize * size + x as usize] = [0xFF; 4];
        }
    };
    for wire in wires {
        let mut prev: Option<(i64, i64)> = None;
        for p in &wire.points {
            if !(p[0].is_finite() && p[1].is_finite()) {
                prev = None;
                continue;
            }
            let (x1, y1) = to_px(p);
            let (mut x0, mut y0) = prev.unwrap_or((x1, y1));
            let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
            let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
            let mut err = dx + dy;
            loop {
                plot(x0, y0);
                if x0 == x1 && y0 == y1 {
                    break;
                }
                let e2 = 2 * err;
                if e2 >= dy {
                    err += dy;
                    x0 += sx;
                }
                if e2 <= dx {
                    err += dx;
                    y0 += sy;
                }
            }
            prev = Some((x1, y1));
        }
    }
    Some(pixels)
}

impl Scene {
    /// Rename a block definition: re-key its record, update the Block marker's
    /// name, and repoint every INSERT that referenced the old name so all
    /// instances keep resolving. Returns false if `old` is missing or
    /// anonymous/xref, `new` is invalid or already taken, or the names are
    /// equal (case-insensitive). (#261)
    pub fn rename_block(&mut self, old: &str, new: &str) -> bool {
        if !crate::scene::valid_block_name(new) {
            return false;
        }
        if old.eq_ignore_ascii_case(new) {
            return false;
        }
        if self.session.document.block_records.get(new).is_some() {
            return false;
        }
        // Anonymous (*) names are program-owned and re-numbered on save; an
        // xref('|') symbol name is bound to the referenced file.
        if self
            .session.document
            .block_records
            .get(old)
            .map(|br| {
                br.is_anonymous() || br.flags.is_xref || br.flags.is_xref_overlay || br.name.contains('|')
            })
            .unwrap_or(true)
        {
            return false;
        }
        let Ok(record) =
            crate::scene::block_authoring::rename_definition(&mut self.session.document, old, new)
        else {
            return false;
        };
        // Repoint every INSERT reference so all instances keep resolving.
        let mut repointed = Vec::new();
        for e in self.session.document.entities_mut() {
            if let EntityType::Insert(ins) = e {
                if ins.block_name.eq_ignore_ascii_case(old) {
                    ins.block_name = new.to_string();
                    repointed.push((ins.common.handle, ChangeKind::Modified));
                }
            }
        }
        self.invalidate_dependency_index();
        self.bump_entities_restyled_with_block_deps(
            &repointed,
            &[record],
            &[old.to_string(), new.to_string()],
        );
        true
    }

    /// The definitions an operator can place by name. Generated records
    /// (`*U`, `*D`, …) are not definitions anybody authored, so listing them
    /// would advertise a block nobody made. Sorted by name, ignoring case,
    /// as the block lists show them.
    pub fn custom_block_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.placeable_block_names().map(str::to_string).collect();
        names.sort_by_cached_key(|name| name.to_lowercase());
        names
    }

    /// The names of [`Self::custom_block_names`], unsorted and not copied.
    pub fn placeable_block_names(&self) -> impl Iterator<Item = &str> {
        self.session.document
            .block_records
            .iter()
            .filter(|br| !br.is_standard() && !br.is_layout() && !br.is_anonymous())
            .map(|br| br.name.as_str())
    }

    pub fn create_block_from_entities(
        &mut self,
        handles: &[Handle],
        name: &str,
        world_to_block: &document::types::Transform,
        block_to_world: &document::types::Transform,
    ) -> Result<Handle, String> {
        self.create_block_with_options(CreateBlockOptions {
            name: name.to_string(),
            handles: handles.to_vec(),
            base_point: glam::DVec3::ZERO,
            world_to_block: *world_to_block,
            block_to_world: *block_to_world,
            mode: BlockObjectMode::Convert,
            annotative: false,
            match_orientation: false,
            scale_uniformly: false,
            allow_exploding: true,
            unit: 0,
            description: String::new(),
            hyperlink_url: String::new(),
            hyperlink_desc: String::new(),
            redefine: false,
        })
    }

    pub fn create_block_with_options(
        &mut self,
        options: CreateBlockOptions,
    ) -> Result<Handle, String> {
        // Base-point contract: the contents are stored *relative to the picked
        // base* because `world_to_block` already subtracts it, so the
        // definition's own `Block.base_point` stays ZERO and the picked base
        // becomes the block origin (inserting at a point puts that point where
        // the base was). Callers must not also store the picked base in the
        // definition — that would subtract it twice. Imported definitions,
        // whose geometry arrives relative to their own base point, keep that
        // base point and are never rewritten here.
        let name = options.name.trim();
        if name.is_empty() {
            return Err("Block name cannot be empty.".into());
        }
        if name.starts_with('*') {
            return Err("Block name cannot start with '*'.".into());
        }

        let existing = self
            .session.document
            .block_records
            .get(name)
            .map(|br| (br.handle, br.block_entity_handle));

        let mut member_changes: Vec<(Handle, ChangeKind)> = Vec::new();
        let (br_handle, block_handle, stale_end) =
            if let Some((existing_br_h, existing_blk_h)) = existing {
                if !options.redefine {
                    return Err(format!("Block \"{name}\" already exists."));
                }
                self.empty_block_definition(&options, (existing_br_h, existing_blk_h), &mut member_changes)
            } else {
                self.new_block_definition(&options)?
            };
        self.write_block_definition_xdata(br_handle, block_handle, &options);

        // The definition draws its contents in the order they are added, so
        // they go in as they are drawn, not as they were picked.
        let sources =
            ocs_session::copy_entities::in_drawing_order(&self.session.document, &options.handles);
        let source_entities: Vec<_> = sources
            .into_iter()
            .filter_map(|h| self.session.document.get_entity(h).cloned().map(|e| (h, e)))
            .collect();
        // No objects at all defines an empty block (the reference's
        // "Continue" / an empty selection at -BLOCK); objects that all vanished
        // are an error.
        if source_entities.is_empty() && !options.handles.is_empty() {
            // A rejected body still leaves a structurally complete definition.
            let _ = self.close_block_definition(name, br_handle, stale_end);
            return Err("No valid entities selected for block creation.".into());
        }

        let local = EntityTransform::Affine(options.world_to_block);
        let mut taken = rustc_hash::FxHashMap::default();
        for (old_handle, mut entity) in source_entities {
            crate::entities::dispatch::apply_transform(&mut entity, &local);
            entity = crate::scene::explode::normalize_entity_for_block(entity);
            if matches!(&entity, EntityType::Table(_)) {
                Self::reset_clone_subhandles(&mut self.session.document, &mut entity);
            }
            entity.common_mut().handle = Handle::NULL;
            entity.common_mut().owner_handle = br_handle;
            self.session.ensure_image_definition(&mut entity);
            let handle = match self.session.document.add_entity(entity) {
                Ok(handle) => handle,
                Err(error) => {
                    let _ = self.close_block_definition(name, br_handle, stale_end);
                    return Err(error.to_string());
                }
            };
            // An image draws from its cached model, not the entity (#2149).
            self.reseed_derived_caches(handle);
            member_changes.push((handle, ChangeKind::Added));
            taken.insert(old_handle, handle);
        }
        // The members go with one another before the originals go: a leader still
        // pointing at the original of its text would be erased with it.
        self.own_extension_dictionaries(&taken);
        let document = &mut self.session.document;
        ocs_session::copy_fixups::remap_leader_annotations(document, &taken);
        crate::scene::modify::remap_copied_reactors(document, &taken);
        self.copy_hatch_associations(&taken);
        if options.mode != BlockObjectMode::Retain {
            // Only what the block took: a text left out of it stays when its
            // leader went in.
            let originals: Vec<Handle> = taken.into_keys().collect();
            self.erase_entities_exact(&originals);
        }

        self.close_block_definition(name, br_handle, stale_end)?;

        // The record advertises an attributed block whenever its body holds
        // attribute definitions, and those definitions are what the reference
        // below is built from.
        let definitions = self.attribute_definitions_of(name);
        Self::sync_attribute_flag(&mut self.session.document, name);

        let mut insert_handle = Handle::NULL;
        // An empty definition has nothing to convert into a reference.
        if options.mode == BlockObjectMode::Convert
            && !options.handles.is_empty()
        {
            insert_handle = self.insert_converted(&options, &definitions);
        }

        // The definition's thumbnail (BLOCK_RECORD 310), as the format keeps it.
        let thumbnail = self.block_thumbnail(name);
        if let Some(br) = self.session.document.block_records.get_mut(name) {
            br.preview_data = thumbnail;
        }

        // Advance the block epoch for the touched definition and any consumers.
        self.bump_entities_restyled_with_block_deps(
            &member_changes,
            &[br_handle],
            &[name.to_string()],
        );
        Ok(insert_handle)
    }

    /// Take the members out of the definition `existing` (its record and its
    /// BLOCK) that `options` defines again, and give it the new properties.
    /// Returns the record, the BLOCK and the BLOCK_END left behind.
    fn empty_block_definition(
        &mut self,
        options: &CreateBlockOptions,
        existing: (Handle, Handle),
        member_changes: &mut Vec<(Handle, ChangeKind)>,
    ) -> (Handle, Handle, Option<Handle>) {
        let name = options.name.trim();
        let (existing_br_h, existing_blk_h) = existing;
        // Remove all existing entities owned by this block record (except Block/BlockEnd)
        let owned: Vec<Handle> = self
            .session.document
            .entities()
            .filter(|e| {
                e.common().owner_handle == existing_br_h
                    && !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_))
            })
            .map(|e| e.common().handle)
            .collect();
        for h in owned {
            self.remove_image_definition_reactor(h);
            self.session.document.remove_entity(h);
            self.clear_derived_caches_for(h);
            member_changes.push((h, ChangeKind::Removed));
        }
        // Update existing BlockRecord fields
        if let Some(br) = self.session.document.block_records.get_mut(name) {
            br.units = options.unit;
            br.description = options.description.clone();
            br.explodable = options.allow_exploding;
            br.scale_uniformly = options.scale_uniformly || options.annotative;
        }
        // Update existing Block entity fields
        if let Some(EntityType::Block(b)) = self.session.document.get_entity_mut(existing_blk_h) {
            b.description = options.description.clone();
            // The new contents are baked relative to the picked base (see
            // the contract above), so the definition's base point has to
            // go back to ZERO. Leaving an imported definition's non-zero
            // base point here would subtract the picked base twice.
            b.base_point = document::types::Vector3::ZERO;
        }
        let stale_end = self
            .session.document
            .block_records
            .get(name)
            .map(|br| br.block_end_handle)
            .filter(|handle| !handle.is_null());
        (existing_br_h, existing_blk_h, stale_end)
    }

    /// A block record and its BLOCK for `options`, without members or an end.
    fn new_block_definition(
        &mut self,
        options: &CreateBlockOptions,
    ) -> Result<(Handle, Handle, Option<Handle>), String> {
        let name = options.name.trim();
        let next = self.session.document.next_handle();
        let br_handle = Handle::new(next);
        let block_handle = Handle::new(next + 1);

        let mut block_record = document::tables::BlockRecord::new(name);
        block_record.handle = br_handle;
        block_record.block_entity_handle = block_handle;
        block_record.units = options.unit;
        block_record.description = options.description.clone();
        block_record.explodable = options.allow_exploding;
        block_record.scale_uniformly = options.scale_uniformly || options.annotative;
        self.session.document
            .block_records
            .add(block_record)
            .map_err(|e| e.to_string())?;

        let mut block = Block::new(name, document::types::Vector3::ZERO);
        block.common.handle = block_handle;
        block.common.owner_handle = br_handle;
        block.description = options.description.clone();
        self.session.document
            .add_entity(EntityType::Block(Box::new(block)))
            .map_err(|e| e.to_string())?;
        Ok((br_handle, block_handle, None))
    }

    fn attribute_definitions_of(&self, name: &str) -> Vec<document::entities::AttributeDefinition> {
        self.session.document
            .entities_in_block(name)
            .filter_map(|entity| match entity {
                EntityType::AttributeDefinition(definition) => Some(definition.as_ref().clone()),
                _ => None,
            })
            .collect()
    }

    /// The reference that stands where the objects a block took were drawn.
    fn insert_converted(
        &mut self,
        options: &CreateBlockOptions,
        definitions: &[document::entities::AttributeDefinition],
    ) -> Handle {
        let name = options.name.trim();
        let mut insert = DxfInsert::new(name, document::types::Vector3::ZERO);
        document::Entity::apply_transform(&mut insert, &options.block_to_world);
        // Each definition contributes a reference of its own, seeded from
        // its default and placed where the definition draws it, so the
        // converted objects read as the attributed block they became.
        let base = crate::scene::render_graph::block_base_point(&self.session.document, name);
        let place = crate::scene::render_graph::insert_transform_with_base(&insert, base);
        for definition in definitions {
            let mut attribute =
                document::entities::AttributeEntity::from_definition(definition, None);
            document::Entity::apply_transform(&mut attribute, &place);
            insert.attributes.push(attribute);
        }
        self.add_entity(EntityType::Insert(Box::new(insert)))
    }

    /// Give each member taken into a block (`taken`: original to member) an
    /// extension dictionary of its own: the member came with a reference to
    /// the original's, which still named the original as its owner (#6385).
    fn own_extension_dictionaries(&mut self, taken: &rustc_hash::FxHashMap<Handle, Handle>) {
        let mut roots: Vec<(Handle, Handle, Handle)> = taken
            .iter()
            .filter_map(|(&old, &new)| {
                let root = self.session.document.get_entity(new)?.common().xdictionary_handle?;
                Some((old, new, root))
            })
            .collect();
        if roots.is_empty() {
            return;
        }
        roots.sort_unstable_by_key(|(old, ..)| old.value());
        let none = rustc_hash::FxHashMap::default();
        for (old, new, root) in roots {
            let copy = ocs_session::Session::clone_xdict_tree(
                &mut self.session.document,
                old,
                root,
                new,
                &none,
                &none,
                &mut Vec::new(),
            );
            if let Some(entity) = self.session.document.get_entity_mut(new) {
                entity.common_mut().xdictionary_handle = copy;
            }
        }
    }

    /// Finish the definition `name`: append an ENDBLK whose handle follows
    /// every body entity, then point the record at it. `stale` — the ENDBLK a
    /// redefine replaces — is dropped once the fresh terminator exists. A
    /// definition whose body is rejected still gets its terminator, so the
    /// record never names a missing object.
    fn close_block_definition(
        &mut self,
        name: &str,
        br_handle: Handle,
        stale: Option<Handle>,
    ) -> Result<(), String> {
        let end_handle = self.session.document.allocate_handle();
        let mut block_end = BlockEnd::new();
        block_end.common.handle = end_handle;
        block_end.common.owner_handle = br_handle;
        self.session.document
            .add_entity(EntityType::BlockEnd(block_end))
            .map_err(|e| e.to_string())?;
        if let Some(stale) = stale {
            // A record can name body geometry as its terminator; removing it
            // blindly would delete the drawing, so only a real ENDBLK owned by
            // this record (or unowned) is replaced.
            let removable = matches!(
                self.session.document.get_entity(stale),
                Some(EntityType::BlockEnd(block))
                    if block.common.owner_handle.is_null()
                        || block.common.owner_handle == br_handle
            );
            if removable {
                self.session.document.remove_entity(stale);
            }
        }
        if let Some(record) = self.session.document.block_records.get_mut(name) {
            record.block_end_handle = end_handle;
        }
        Ok(())
    }

    /// Re-append the terminator of `name` after its current body — for a
    /// definition whose contents grew after it was created (a block-editor
    /// save, a reference-edit save). A definition already terminated after its
    /// body is left untouched.
    pub fn reterminate_block_definition(&mut self, name: &str) -> Result<(), String> {
        let Some((br_handle, end, last_body)) =
            self.session.document.block_records.get(name).map(|record| {
                let last_body = record
                    .entity_handles
                    .iter()
                    .map(|handle| handle.value())
                    .max()
                    .unwrap_or(0);
                (record.handle, record.block_end_handle, last_body)
            })
        else {
            return Err(format!("Block \"{name}\" does not exist."));
        };
        if !end.is_null()
            && end.value() > last_body
            && matches!(self.session.document.get_entity(end), Some(EntityType::BlockEnd(_)))
        {
            return Ok(());
        }
        let stale = (!end.is_null()).then_some(end);
        self.close_block_definition(name, br_handle, stale)
    }

    /// A 40 × 40, 32-bit bottom-up DIB of the block's geometry: white strokes
    /// on the dark preview background, fitted with a one-pixel margin. Empty
    /// for a block without drawable geometry.
    pub fn block_thumbnail(&self, name: &str) -> Vec<u8> {
        const SIZE: usize = 40;
        let Some(pixels) = wire_thumbnail_bgra(&self.block_preview_wires(name), SIZE) else {
            return Vec::new();
        };
        let mut dib = Vec::with_capacity(40 + SIZE * SIZE * 4);
        for value in [40u32, SIZE as u32, SIZE as u32] {
            dib.extend_from_slice(&value.to_le_bytes());
        }
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&32u16.to_le_bytes());
        for value in [0u32, (SIZE * SIZE * 4) as u32, 1, 1, 0, 0] {
            dib.extend_from_slice(&value.to_le_bytes());
        }
        for pixel in pixels {
            dib.extend_from_slice(&pixel);
        }
        dib
    }

    /// The definition-level xdata of a block, kept on its block record the
    /// way the format stores it: `AcadAnnotative` (`AnnotativeData { 1 1 }`)
    /// for an annotative block, `AcadAnnoPO` when its orientation matches the
    /// layout, and the `PE_URL` hyperlink. Markers an older definition kept
    /// on its BLOCK entity are dropped.
    pub fn write_block_definition_xdata(
        &mut self,
        br_handle: Handle,
        block_handle: Handle,
        options: &CreateBlockOptions,
    ) {
        use document::xdata::{ExtendedDataRecord, XDataValue as V};
        for app in ["AcadAnnotative", "AcadAnnoPO", "PE_URL"] {
            crate::entities::dispatch::set_entity_xdata(&mut self.session.document, block_handle, app, None);
            self.session.document.remove_object_xdata_record(br_handle, app);
        }
        let mut records = Vec::new();
        if options.annotative {
            let mut anno = ExtendedDataRecord::new("AcadAnnotative");
            for value in [
                V::String("AnnotativeData".into()),
                V::ControlString("{".into()),
                V::Integer16(1),
                V::Integer16(1),
                V::ControlString("}".into()),
            ] {
                anno.add_value(value);
            }
            records.push(anno);
            if options.match_orientation {
                let mut po = ExtendedDataRecord::new("AcadAnnoPO");
                po.add_value(V::Integer16(1));
                records.push(po);
            }
        }
        let url = options.hyperlink_url.trim();
        if !url.is_empty() {
            let mut link = ExtendedDataRecord::new("PE_URL");
            link.add_value(V::String(url.to_string()));
            link.add_value(V::ControlString("{".into()));
            let description = options.hyperlink_desc.trim();
            if !description.is_empty() {
                link.add_value(V::String(description.to_string()));
            }
            link.add_value(V::ControlString("{".into()));
            link.add_value(V::Integer32(0));
            link.add_value(V::ControlString("}".into()));
            link.add_value(V::ControlString("}".into()));
            records.push(link);
        }
        for record in records {
            if !self.session.document.app_ids.contains(&record.application_name) {
                let mut app = document::tables::AppId::new(&record.application_name);
                app.handle = self.session.document.allocate_handle();
                let _ = self.session.document.app_ids.add(app);
            }
            self.session.document.set_object_xdata_record(br_handle, record);
        }
    }

    /// Define a new block named `name` from `entities` (owned, not yet in the
    /// document), with `base` as its insertion origin. Unlike
    /// [`create_block_from_entities`] this does NOT place an insert — the
    /// caller starts an interactive insert so paste-as-block can prompt for the
    /// drop point. The geometry comes from the clipboard rather than live
    /// entities, so there is nothing to stage or erase. (#129)
    ///
    /// Create a block definition from already-owned entities (no source
    /// entities in the document are read or erased). Entities are translated by
    /// `-base` into block-local coordinates, added into the new block record,
    /// and sealed with a BlockEnd terminator.
    pub fn define_block_from_owned_entities(
        &mut self,
        entities: Vec<EntityType>,
        name: &str,
        base: glam::DVec3,
    ) -> Result<Vec<Handle>, String> {
        let (_, handles) = self.define_block_from_owned_entities_with_bump(entities, name, &EntityTransform::Translate(-base), true, false)?;
        Ok(handles)
    }

    /// [`Self::define_block_from_owned_entities`] that leaves the solids
    /// unmeshed: they are marked pending, and the caller has them meshed
    /// together (`finish_pending_meshes`, or the background job).
    pub fn define_block_with_pending_solids(
        &mut self,
        entities: Vec<EntityType>,
        name: &str,
        base: glam::DVec3,
    ) -> Result<Vec<Handle>, String> {
        let (_, handles) = self.define_block_from_owned_entities_with_bump(entities, name, &EntityTransform::Translate(-base), true, true)?;
        Ok(handles)
    }

    pub fn define_block_from_owned_entities_unbumped(
        &mut self,
        entities: Vec<EntityType>,
        name: &str,
        local: &EntityTransform,
    ) -> Result<(Handle, Vec<Handle>), String> {
        self.define_block_from_owned_entities_with_bump(entities, name, local, false, false)
    }

    fn define_block_from_owned_entities_with_bump(
        &mut self,
        entities: Vec<EntityType>,
        name: &str,
        local: &EntityTransform,
        bump: bool,
        defer_solids: bool,
    ) -> Result<(Handle, Vec<Handle>), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Block name cannot be empty.".into());
        }
        if name.starts_with('*') {
            return Err("Block name cannot start with '*'.".into());
        }
        if self.session.document.block_records.get(name).is_some() {
            return Err(format!("Block \"{name}\" already exists."));
        }
        if entities.is_empty() {
            return Err("Nothing to make into a block.".into());
        }

        let br_handle = self.session.add_block_record(name, document::types::Vector3::ZERO)?;
        let mut entity_handles = Vec::with_capacity(entities.len());
        for mut entity in entities {
            crate::entities::dispatch::apply_transform(&mut entity, local);
            let mut entity = crate::scene::explode::normalize_entity_for_block(entity);
            // An OLE frame's picture is sized by whether its owner is in view.
            entity.common_mut().owner_handle = br_handle;
            let image = self.image_seed_for(&entity);
            let handle = self.session.add_block_member(br_handle, entity)?;
            if let Some(image) = image {
                self.models.images.insert(handle, image);
            }
            entity_handles.push(handle);
        }
        self.session.close_block_definition(br_handle, name)?;
        // Solids, surfaces and meshes of a definition draw through their
        // instanced block meshes, which only a tessellation pass creates.
        if defer_solids {
            let (pending, now): (Vec<Handle>, Vec<Handle>) = entity_handles
                .iter()
                .partition(|&&handle| self.solid_can_wait(handle));
            self.models.pending_meshes.extend(pending);
            self.refresh_meshes_for_handles(&now);
        } else {
            self.refresh_meshes_for_handles(&entity_handles);
        }
        if bump {
            let changes: Vec<(Handle, ChangeKind)> = entity_handles
                .iter()
                .copied()
                .map(|h| (h, ChangeKind::Added))
                .collect();
            // Block defns don't render on their own, but the geometry cache must
            // pick up the new definition so the interactive insert can preview it.
            self.bump_entities_restyled_with_block_deps(
                &changes,
                &[br_handle],
                &[name.to_string()],
            );
        }
        Ok((br_handle, entity_handles))
    }

    /// Recreate a block definition verbatim — the entities are already in
    /// block-local coordinates (unlike `define_block_from_owned_entities`,
    /// which folds in a base offset). No-op if the block already exists.
    /// Used when pasting an INSERT whose block this drawing lacks. (#135)
    pub fn define_block_raw(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
        entities: Vec<EntityType>,
    ) {
        self.define_block_raw_with_bump(name, base_point, entities, true);
    }

    pub fn define_block_raw_unbumped(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
        entities: Vec<EntityType>,
    ) {
        self.define_block_raw_with_bump(name, base_point, entities, false);
    }

    fn define_block_raw_with_bump(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
        entities: Vec<EntityType>,
        bump: bool,
    ) {
        let Some((br_handle, added)) = self.session.define_block_raw(name, base_point, entities) else {
            return;
        };
        self.refresh_meshes_for_handles(&added);
        if bump {
            let changes: Vec<(Handle, ChangeKind)> = added
                .iter()
                .copied()
                .map(|h| (h, ChangeKind::Added))
                .collect();
            self.bump_entities_restyled_with_block_deps(
                &changes,
                &[br_handle],
                &[name.to_string()],
            );
        }
    }

    /// Replace the contents and base point of block `name`, defining it when
    /// absent. References keep pointing at it and show the new contents.
    /// Refuses and returns Err if the new contents lead back to `name` directly or transitively.
    pub fn redefine_block_raw(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
        entities: Vec<EntityType>,
    ) -> Result<(), String> {
        self.redefine_block_members(name, base_point, entities, false)
    }

    /// [`Self::redefine_block_raw`] for contents drawn again: an entity that has the handle of
    /// a member of the block takes that member's place under the same handle, so that what
    /// refers to it, such as a dimension, follows.
    pub fn redraw_block_raw(&mut self, name: &str, entities: Vec<EntityType>) -> Result<(), String> {
        self.redefine_block_members(name, document::types::Vector3::ZERO, entities, true)
    }

    fn redefine_block_members(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
        entities: Vec<EntityType>,
        keep_handles: bool,
    ) -> Result<(), String> {
        for entity in &entities {
            if let EntityType::Insert(ins) = entity {
                if crate::scene::block_service::would_create_cycle(
                    &self.session.document,
                    name,
                    &ins.block_name,
                ) {
                    return Err(crate::scene::block_service::circular_dependency_error(
                        name,
                        &ins.block_name,
                    ));
                }
            }
        }
        let Some((br_handle, block_handle)) = self
            .session.document
            .block_records
            .get(name)
            .map(|br| (br.handle, br.block_entity_handle))
        else {
            self.define_block_raw(name, base_point, entities);
            return Ok(());
        };
        let stale_end = self
            .session.document
            .block_records
            .get(name)
            .map(|br| br.block_end_handle)
            .filter(|handle| !handle.is_null());
        if self.block_edit.block_edit_block == Some(br_handle) {
            return Err(format!(
                "block \"{name}\" is open in the Block Editor; close it before redefining"
            ));
        }
        let owned: Vec<Handle> = self
            .session.document
            .entities()
            .filter(|e| {
                e.common().owner_handle == br_handle
                    && !matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_))
            })
            .map(|e| e.common().handle)
            .collect();
        for h in &owned {
            self.remove_image_definition_reactor(*h);
            self.session.document.remove_entity(*h);
            self.clear_derived_caches_for(*h);
        }
        if let Some(EntityType::Block(block)) = self.session.document.get_entity_mut(block_handle) {
            block.base_point = base_point;
        }
        // The old contents' meshes go with them; the new ones are built.
        let mut added = Vec::with_capacity(entities.len());
        let mut changes = Vec::with_capacity(owned.len() + entities.len());
        let mut left: rustc_hash::FxHashSet<Handle> = owned.iter().copied().collect();
        for entity in entities {
            let handle = Some(entity.common().handle)
                .filter(|h| keep_handles && left.remove(h))
                .unwrap_or(Handle::NULL);
            if let Ok(h) = self.session.add_block_member_as(br_handle, entity, handle) {
                added.push(h);
                changes.push((h, if h == handle { ChangeKind::Modified } else { ChangeKind::Added }));
            }
        }
        changes.extend(owned.iter().filter(|h| left.contains(h)).map(|h| (*h, ChangeKind::Removed)));
        self.close_block_definition(name, br_handle, stale_end)?;
        Self::sync_attribute_flag(&mut self.session.document, name);
        self.refresh_meshes_for_handles(&added);
        self.bump_entities_restyled_with_block_deps(&changes, &[br_handle], &[name.to_string()]);
        Ok(())
    }
}
