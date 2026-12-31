//! Anonymous blocks (`*U1`, …) carried between drawings. Their names are
//! numbers each drawing hands out for itself, so the same name says nothing
//! about the content: a carried one whose name this drawing uses for another
//! block takes a name that is free here, and its references follow.

use super::{BlockDef, ClipboardDeps};
use document::entities::EntityCommon;
use document::{Document, EntityType, Handle};
use rustc_hash::{FxHashMap, FxHashSet};

/// Dimension and table pictures (`*D`, `*T`) belong to one object, and every
/// paste makes its own.
fn is_anonymous(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next() == Some('*')
        && chars.next().is_some_and(|c| !matches!(c.to_ascii_uppercase(), 'D' | 'T' | 'M' | 'P'))
}

/// The name of the dynamic block that `record` is an evaluated copy of.
pub(super) fn evaluated_from(doc: &Document, record: Handle) -> Option<String> {
    let source = doc
        .object_xdata(record)?
        .get_record(crate::block_authoring::REPRESENTATION_TAG)?
        .values
        .iter()
        .find_map(|value| match value {
            document::xdata::XDataValue::Handle(handle) if !handle.is_null() => Some(*handle),
            _ => None,
        })?;
    doc.block_records
        .iter()
        .find(|record| record.handle == source)
        .map(|record| record.name.clone())
}

/// `entity` without what only its own drawing gives a meaning to.
fn portable(scratch: &mut Document, entity: &EntityType) -> EntityType {
    let mut entity = entity.clone();
    ocs_model::entities::doc_edit::reset_clone_subhandles(scratch, &mut entity);
    let common = entity.common_mut();
    *common = EntityCommon {
        layer: std::mem::take(&mut common.layer),
        color: common.color,
        line_weight: common.line_weight,
        linetype: std::mem::take(&mut common.linetype),
        linetype_scale: common.linetype_scale,
        transparency: common.transparency,
        invisible: common.invisible,
        ..EntityCommon::default()
    };
    entity
}

/// Whether the block `doc` has under the name of `def` is that same block.
fn same_block(doc: &Document, def: &BlockDef) -> bool {
    let Some(record) = doc.block_records.get(&def.name) else {
        return false;
    };
    let base_point = match doc.get_entity(record.block_entity_handle) {
        Some(EntityType::Block(block)) => block.base_point,
        _ => document::types::Vector3::ZERO,
    };
    let members: Vec<&EntityType> = record
        .entity_handles
        .iter()
        .filter_map(|handle| doc.get_entity(*handle))
        .filter(|entity| !matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_)))
        .collect();
    if base_point != def.base_point
        || members.len() != def.entities.len()
        || evaluated_from(doc, record.handle) != def.evaluated_from
    {
        return false;
    }
    if members.iter().zip(&def.entities).all(|(here, carried)| *here == carried) {
        return true;
    }
    let (mut here_ids, mut carried_ids) = (Document::new(), Document::new());
    members.iter().zip(&def.entities).all(|(here, carried)| {
        portable(&mut here_ids, here) == portable(&mut carried_ids, carried)
    })
}

/// The carried anonymous blocks whose name is another block's in `doc`, with
/// the anonymous blocks that show one of them.
fn taken(doc: &Document, blocks: &[BlockDef]) -> FxHashSet<String> {
    let mut taken: FxHashSet<String> = blocks
        .iter()
        .filter(|def| {
            is_anonymous(&def.name) && doc.block_records.contains(&def.name) && !same_block(doc, def)
        })
        .map(|def| def.name.to_uppercase())
        .collect();
    if taken.is_empty() {
        return taken;
    }
    loop {
        let more: Vec<String> = blocks
            .iter()
            .filter(|def| {
                is_anonymous(&def.name)
                    && doc.block_records.contains(&def.name)
                    && !taken.contains(&def.name.to_uppercase())
                    && def.entities.iter().any(|entity| {
                        matches!(entity, EntityType::Insert(reference)
                            if taken.contains(&reference.block_name.to_uppercase()))
                    })
            })
            .map(|def| def.name.to_uppercase())
            .collect();
        if more.is_empty() {
            return taken;
        }
        taken.extend(more);
    }
}

/// Whether carrying `deps` into `doc` needs [`free_names`].
pub fn names_clash(doc: &Document, deps: &ClipboardDeps) -> bool {
    !taken(doc, &deps.blocks).is_empty()
}

/// Give each carried anonymous block whose name `doc` uses for another block
/// a name that is free, in `deps` and in the references of `entities`.
pub fn free_names(doc: &Document, deps: &mut ClipboardDeps, entities: &mut [EntityType]) {
    let taken = taken(doc, &deps.blocks);
    if taken.is_empty() {
        return;
    }
    let mut used: FxHashSet<String> = deps.blocks.iter().map(|def| def.name.to_uppercase()).collect();
    let mut names: FxHashMap<String, String> = FxHashMap::default();
    for def in &deps.blocks {
        let old = def.name.to_uppercase();
        if !taken.contains(&old) {
            continue;
        }
        let prefix: String = old.chars().take(2).collect();
        let mut n = 1u64;
        let mut free = format!("{prefix}{n}");
        while used.contains(&free) || doc.block_records.contains(&free) {
            n += 1;
            free = format!("{prefix}{n}");
        }
        used.insert(free.clone());
        names.insert(old, free);
    }
    let follow = |entity: &mut EntityType| {
        if let EntityType::Insert(reference) = entity {
            if let Some(name) = names.get(&reference.block_name.to_uppercase()) {
                reference.block_name = name.clone();
            }
        }
    };
    for def in &mut deps.blocks {
        if let Some(name) = names.get(&def.name.to_uppercase()) {
            def.name = name.clone();
        }
        def.entities.iter_mut().for_each(follow);
    }
    entities.iter_mut().for_each(follow);
    deps.toolset.rename_blocks(|name| names.get(&name.to_uppercase()).cloned());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::kernel::{paste_entities_kernel, PasteSpace};
    use document::entities::{Circle, Insert, Line};
    use document::types::Vector3;

    fn circle(radius: f64) -> EntityType {
        let mut circle = Circle::new();
        circle.radius = radius;
        EntityType::Circle(circle)
    }

    fn reference(name: &str) -> EntityType {
        EntityType::Insert(Box::new(Insert::new(name.to_string(), Vector3::ZERO)))
    }

    fn drawing(blocks: &[(&str, Vec<EntityType>)]) -> Document {
        let mut doc = Document::new();
        for (name, members) in blocks {
            ocs_model::entities::doc_edit::define_block_raw_doc(&mut doc, name, Vector3::ZERO, members);
        }
        doc
    }

    /// Paste a reference to `name` of `source` into `target`; the name the
    /// pasted reference has.
    fn paste(source: &Document, name: &str, target: &mut Document) -> String {
        let entities = [reference(name)];
        let deps = ClipboardDeps::capture(source, &entities);
        let (pasted, _) = paste_entities_kernel(target, &entities, &deps, None, PasteSpace::Model);
        match target.get_entity(pasted[0]) {
            Some(EntityType::Insert(insert)) => insert.block_name.clone(),
            other => panic!("no reference: {other:?}"),
        }
    }

    fn radius(doc: &Document, name: &str) -> f64 {
        let record = doc.block_records.get(name).expect("defined");
        crate::block_authoring::members(doc, record.handle)
            .iter()
            .find_map(|h| match doc.get_entity(*h) {
                Some(EntityType::Circle(circle)) => Some(circle.radius),
                _ => None,
            })
            .expect("a circle")
    }

    #[test]
    fn a_pasted_anonymous_block_keeps_its_own_content() {
        let source = drawing(&[("*U1", vec![circle(5.0)])]);
        let mut target = drawing(&[("*U1", vec![circle(2.0)]), ("*U2", vec![circle(3.0)])]);
        let name = paste(&source, "*U1", &mut target);
        assert_eq!(name, "*U3");
        assert_eq!(radius(&target, "*U3"), 5.0);
        assert_eq!(radius(&target, "*U1"), 2.0);
        assert!(target.block_records.get("*U3").unwrap().flags.anonymous);
    }

    #[test]
    fn the_same_anonymous_block_is_not_doubled() {
        let mut source = drawing(&[("*U1", vec![circle(5.0)])]);
        // The other drawing has it under other handles.
        let mut target = drawing(&[("SHIFT", vec![circle(1.0)]), ("*U1", vec![circle(5.0)])]);
        assert_eq!(paste(&source, "*U1", &mut target), "*U1");
        let own = source.clone();
        assert_eq!(paste(&own, "*U1", &mut source), "*U1");
        let count = |doc: &Document| doc.block_records.iter().filter(|r| r.name.starts_with("*U")).count();
        assert_eq!((count(&source), count(&target)), (1, 1));
    }

    #[test]
    fn a_nested_anonymous_block_follows_its_reference() {
        let line = || EntityType::Line(Line::new());
        let source = drawing(&[
            ("*U1", vec![circle(5.0)]),
            ("*U2", vec![line(), reference("*U1")]),
            ("FRAME", vec![reference("*U2")]),
        ]);
        let mut target = drawing(&[
            ("*U1", vec![circle(2.0)]),
            ("*U2", vec![line(), reference("*U1")]),
        ]);
        paste(&source, "FRAME", &mut target);
        let nested = |doc: &Document, name: &str| {
            let record = doc.block_records.get(name).expect("defined").handle;
            crate::block_authoring::members(doc, record)
                .iter()
                .find_map(|h| match doc.get_entity(*h) {
                    Some(EntityType::Insert(insert)) => Some(insert.block_name.clone()),
                    _ => None,
                })
                .expect("a reference")
        };
        let middle = nested(&target, "FRAME");
        assert_ne!(middle, "*U2");
        assert_eq!(radius(&target, &nested(&target, &middle)), 5.0);
        assert_eq!(nested(&target, "*U2"), "*U1");
    }
}
