//! Block definitions written into the drawing: a record, its BLOCK entity,
//! the members and the closing ENDBLK. The scene refreshes its meshes and
//! caches for the members after these.

use crate::*;

impl Session {
    /// Add the record and BLOCK entity of a new definition `name` with its
    /// base point; the members follow with [`Self::add_block_member`] and
    /// [`Self::close_block_definition`] ends it. A `*` name is anonymous
    /// unless it names a space. Returns the record's handle.
    pub fn add_block_record(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
    ) -> Result<Handle, String> {
        let next = self.document.next_handle();
        let br_handle = Handle::new(next);
        let block_handle = Handle::new(next + 1);
        let mut block_record = document::tables::BlockRecord::new(name);
        block_record.flags.anonymous = name.starts_with('*')
            && !(block_record.is_model_space() || block_record.is_paper_space());
        block_record.handle = br_handle;
        block_record.block_entity_handle = block_handle;
        self.document
            .block_records
            .add(block_record)
            .map_err(|e| e.to_string())?;
        let mut block = document::entities::Block::new(name, base_point);
        block.common.handle = block_handle;
        block.common.owner_handle = br_handle;
        self.document
            .add_entity(EntityType::Block(Box::new(block)))
            .map_err(|e| e.to_string())?;
        Ok(br_handle)
    }

    /// Add one member to the definition whose record is `record`: a copy
    /// gets fresh sub-handles, the record as its owner, and a raster image
    /// its shared definition. Returns the member's handle.
    pub fn add_block_member(&mut self, record: Handle, entity: EntityType) -> Result<Handle, String> {
        self.add_block_member_as(record, entity, Handle::NULL)
    }

    /// [`Self::add_block_member`] under `handle`, that of the member it takes the place of;
    /// a null one gets a new handle.
    pub fn add_block_member_as(
        &mut self,
        record: Handle,
        mut entity: EntityType,
        handle: Handle,
    ) -> Result<Handle, String> {
        ocs_model::entities::doc_edit::reset_clone_subhandles(&mut self.document, &mut entity);
        entity.common_mut().handle = handle;
        entity.common_mut().owner_handle = record;
        self.ensure_image_definition(&mut entity);
        self.document.add_entity(entity).map_err(|e| e.to_string())
    }

    /// End definition `name` (record `record`): its ENDBLK, allocated after
    /// the body so handle order matches record order, and the record's
    /// attribute flag read back from the body.
    pub fn close_block_definition(&mut self, record: Handle, name: &str) -> Result<(), String> {
        let end_handle = self.document.allocate_handle();
        let mut block_end = document::entities::BlockEnd::new();
        block_end.common.handle = end_handle;
        block_end.common.owner_handle = record;
        self.document
            .add_entity(EntityType::BlockEnd(block_end))
            .map_err(|e| e.to_string())?;
        if let Some(record) = self.document.block_records.get_mut(name) {
            record.block_end_handle = end_handle;
        }
        ocs_model::entities::doc_edit::sync_attribute_flag(&mut self.document, name);
        Ok(())
    }

    /// Recreate block `name` verbatim: `entities` are already block-local
    /// (unlike a definition made from drawn objects, no base offset is
    /// folded in). Returns the new record and the members' handles, or `None`
    /// when the name is empty or the block exists. A member the drawing
    /// refuses is left out.
    pub fn define_block_raw(
        &mut self,
        name: &str,
        base_point: document::types::Vector3,
        entities: Vec<EntityType>,
    ) -> Option<(Handle, Vec<Handle>)> {
        if name.is_empty() || self.document.block_records.get(name).is_some() {
            return None;
        }
        let record = self.add_block_record(name, base_point).ok()?;
        let added: Vec<Handle> = entities
            .into_iter()
            .filter_map(|entity| self.add_block_member(record, entity).ok())
            .collect();
        let _ = self.close_block_definition(record, name);
        Some((record, added))
    }
}
