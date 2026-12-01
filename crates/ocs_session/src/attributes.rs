//! A block reference's attributes given their own identity in the drawing.

use document::{EntityType, Handle};

/// Give a reference that arrived without attributes the ones its definition
/// declares. The routes that ask the operator for values build their own
/// list and keep it; an array copy or a scripted add commits the bare
/// reference, so the declaration is filled in here rather than by every
/// builder that could place one.
pub fn instantiate_attributes(document: &mut document::Document, insert_handle: Handle) {
    let Some(EntityType::Insert(insert)) = document.get_entity(insert_handle) else {
        return;
    };
    if !insert.attributes.is_empty() {
        return;
    }
    let name = insert.block_name.clone();
    let attributes = attributes_from_definitions(document, insert, |_| None);
    if attributes.is_empty() {
        return;
    }
    crate::entities::doc_edit::sync_attribute_flag(document, &name);
    let Some(EntityType::Insert(insert)) = document.get_entity_mut(insert_handle) else {
        return;
    };
    insert.attributes = attributes;
}

/// Give the attributes a reference arrives with their own identity. Whoever
/// builds a reference cannot know its handle yet, so the attributes are
/// adopted here: one already carrying a handle keeps it, one without gets a
/// fresh handle, the reference always becomes their owner, and the set is
/// terminated once there is something to terminate.
pub fn adopt_attributes(document: &mut document::Document, insert_handle: Handle) {
    instantiate_attributes(document, insert_handle);
    let Some(EntityType::Insert(insert)) = document.get_entity(insert_handle) else {
        return;
    };
    let unhandled: Vec<bool> = insert
        .attributes
        .iter()
        .map(|attribute| attribute.common.handle.is_null())
        .collect();
    let text_count = insert
        .attributes
        .iter()
        .filter(|attribute| attribute.common.handle.is_null())
        .filter_map(|attribute| attribute.embedded_mtext.as_ref())
        .filter(|model| model.common.handle.is_null())
        .count();
    let needs_owner = insert
        .attributes
        .iter()
        .any(|attribute| attribute.common.owner_handle != insert_handle);
    let needs_end = !insert.attributes.is_empty() && insert.seqend_handle.is_none();
    if unhandled.iter().all(|null| !*null) && !needs_owner && !needs_end {
        return;
    }
    let handles: Vec<Handle> = (0..unhandled.iter().filter(|null| **null).count())
        .map(|_| document.allocate_handle())
        .collect();
    let text_handles: Vec<Handle> = (0..text_count)
        .map(|_| document.allocate_handle())
        .collect();
    let end = if needs_end {
        Some(document.allocate_handle())
    } else {
        None
    };
    let Some(EntityType::Insert(insert)) = document.get_entity_mut(insert_handle) else {
        return;
    };
    let mut handles = handles.into_iter();
    let mut text_handles = text_handles.into_iter();
    for (attribute, was_null) in insert.attributes.iter_mut().zip(&unhandled) {
        if *was_null {
            attribute.common.handle = handles.next().unwrap_or(Handle::NULL);
            // A multiline attribute brings its text object along, and two
            // objects cannot share one handle.
            if let Some(model) = &mut attribute.embedded_mtext {
                if model.common.handle.is_null() {
                    model.common.handle = text_handles.next().unwrap_or(Handle::NULL);
                }
                model.common.owner_handle = attribute.common.handle;
                model.common.raw_record = None;
                model.common.xdictionary_handle = None;
                model.common.reactors.clear();
            }
        }
        attribute.common.owner_handle = insert_handle;
    }
    if let Some(end) = end {
        insert.seqend_handle = Some(end);
    }
}

/// The attributes `insert` gets from its block's definitions, placed by
/// the reference. `value` answers each definition; `None` keeps its
/// default value.
pub fn attributes_from_definitions(
    document: &document::Document,
    insert: &document::entities::Insert,
    mut value: impl FnMut(&document::entities::AttributeDefinition) -> Option<String>,
) -> Vec<document::entities::AttributeEntity> {
    let name = &insert.block_name;
    let base = crate::entities::block_ref::block_base_point(document, name);
    let place = crate::entities::block_ref::insert_transform_with_base(insert, base);
    document
        .entities_in_block(name)
        .filter_map(|entity| match entity {
            EntityType::AttributeDefinition(definition) => {
                let mut attribute = document::entities::AttributeEntity::from_definition(
                    definition,
                    value(definition),
                );
                document::Entity::apply_transform(&mut attribute, &place);
                Some(attribute)
            }
            _ => None,
        })
        .collect()
}
