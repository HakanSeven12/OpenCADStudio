//! Per-document replacement boundary. Callbacks may edit only the candidate;
//! session registries/global copy maps must not be changed before success.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    storage,
    wire::SavedIfcXrefSnapshotV1,
};
use document::{
    objects::{AssociativeData, ObjectType},
    tables::BlockRecord,
    Document, EntityType, Handle,
};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq)]
pub struct ReloadGuard {
    block: BlockRecord,
    packet: Option<storage::StoredSnapshot>,
    owned: Vec<EntityType>,
    instances: Vec<EntityType>,
    associations: Vec<(Handle, ObjectType)>,
    attachment_context: Vec<EntityType>,
    context_blocks: Vec<BlockRecord>,
}
impl ReloadGuard {
    /// Capture before preparation; an asynchronous result cannot overwrite a
    /// changed target, while unrelated manual drawing edits remain allowed.
    pub fn capture(doc: &Document, key: Handle) -> Result<Self, String> {
        Self::capture_with_snapshot(doc, key).map(|(guard, _)| guard)
    }

    pub fn capture_with_snapshot(
        doc: &Document,
        key: Handle,
    ) -> Result<(Self, Option<SavedIfcXrefSnapshotV1>), String> {
        Self::capture_with_preview(doc, key, None)
    }

    pub fn capture_with_preview(
        doc: &Document,
        key: Handle,
        preview: Option<storage::InstalledSnapshot>,
    ) -> Result<(Self, Option<SavedIfcXrefSnapshotV1>), String> {
        let guard = Self::capture_stored(doc, key)?;
        let snapshot = match (&guard.packet, preview) {
            (Some(current), Some(old)) if old.key == key && current.checksum == old.checksum
                && current.token == old.packet.token => Some(old.packet),
            (Some(current), _) => Some(current.decode()?),
            (None, _) => None,
        };
        Ok((guard, snapshot))
    }

    fn capture_stored(doc: &Document, key: Handle) -> Result<Self, String> {
        let block = doc
            .block_records
            .iter()
            .find(|b| b.handle == key)
            .ok_or("IFC XREF block is missing")?
            .clone();
        let packet = storage::read_stored_snapshot(doc, key)?;
        let mut owned: Vec<_> = doc
            .entities()
            .filter(|e| e.common().owner_handle == key)
            .cloned()
            .collect();
        owned.sort_by_key(|e| e.common().handle.value());
        let mut instances:Vec<_>=doc.entities().filter(|e|matches!(e,EntityType::Insert(i) if i.block_name.eq_ignore_ascii_case(&block.name))).cloned().collect();
        instances.sort_by_key(|e| e.common().handle.value());
        let members: BTreeSet<_> = instances
            .iter()
            .chain(&owned)
            .map(|e| e.common().handle)
            .collect();
        let mut associations: Vec<_> = doc
            .objects
            .iter()
            .filter_map(|(h, o)| {
                let ObjectType::Associative(object) = o else {
                    return None;
                };
                let AssociativeData::DimensionAssociation(a) = &object.data else {
                    return None;
                };
                a.references
                    .iter()
                    .flatten()
                    .any(|r| {
                        r.xrefs
                            .iter()
                            .chain(&r.intersection_objects)
                            .any(|h| members.contains(h))
                    })
                    .then(|| (*h, o.clone()))
            })
            .collect();
        associations.sort_by_key(|(h, _)| h.value());
        let mut related = BTreeSet::new();
        for (_, object) in &associations {
            if let ObjectType::Associative(object) = object {
                if let AssociativeData::DimensionAssociation(a) = &object.data {
                    for r in a.references.iter().flatten() {
                        related.extend(r.xrefs.iter().chain(&r.intersection_objects).copied());
                    }
                }
            }
        }
        let attachment_context: Vec<_> = related
            .into_iter()
            .filter_map(|h| doc.get_entity(h).cloned())
            .collect();
        let mut names = BTreeSet::new();
        for e in &attachment_context {
            if let EntityType::Insert(i) = e {
                names.insert(i.block_name.clone());
            }
        }
        let context_blocks = names
            .into_iter()
            .filter_map(|n| doc.block_records.get(&n).cloned())
            .collect();
        Ok(Self {
            attachment_context,
            context_blocks,
            block,
            packet,
            owned,
            instances,
            associations,
        })
    }
}

/// Stage replacement and packet storage on the CURRENT host clone, committing
/// only after both succeed. The host's existing history boundary owns undo.
/// `replace` must include profile tags, CAD replacement and reference decisions;
/// it must not mutate process/session state or perform external side effects.
pub fn commit_reload<T>(
    doc: &mut Document,
    key: Handle,
    expected: &ReloadGuard,
    packet: &SavedIfcXrefSnapshotV1,
    replace: impl FnOnce(&mut Document) -> Result<T, String>,
) -> Result<T, String> {
    let (candidate, result) = stage_reload(doc, key, expected, packet, replace)?;
    commit_candidate(doc, candidate);
    Ok(result)
}

pub fn stage_reload<T>(
    doc: &Document,
    key: Handle,
    expected: &ReloadGuard,
    packet: &SavedIfcXrefSnapshotV1,
    replace: impl FnOnce(&mut Document) -> Result<T, String>,
) -> Result<(Document, T), String> {
    stage_materialization(doc, key, expected, packet, false, replace).map(|(doc,value,_)|(doc,value))
}

pub fn stage_materialization<T>(
    doc: &Document,
    key: Handle,
    expected: &ReloadGuard,
    packet: &SavedIfcXrefSnapshotV1,
    restore_only: bool,
    replace: impl FnOnce(&mut Document) -> Result<T, String>,
) -> Result<(Document, T, Option<storage::StoredSnapshot>), String> {
    if ReloadGuard::capture_stored(doc, key)? != *expected {
        return Err(
            "IFC reference changed while preparing reload; old accepted state retained".into(),
        );
    }
    let mut candidate = doc.clone();
    let result = replace(&mut candidate)?;
    let stored = if restore_only {
        // The guard owns the exact previously decoded bytes. Restoring body
        // geometry must never write a new snapshot or advance its generation.
        if expected.packet.is_none() || storage::read_stored_snapshot(&candidate, key)? != expected.packet {
            return Err("Saved IFC snapshot changed while restoring display geometry".into());
        }
        None
    } else {
        Some(storage::write_candidate(&mut candidate, key, packet, expected.packet.as_ref())?)
    };
    Ok((candidate, result, stored))
}

/// Publish a fully validated candidate while preserving the host recorder's
/// before images. Clones have a different recorder address. Register every
/// changed/removed old image and every new handle's absence on the live value
/// before its non-fallible replacement. No allocation/validation can fail later.
pub fn commit_candidate(doc: &mut Document, candidate: Document) {
    let old: Vec<_> = doc.entities().map(|e| e.common().handle).collect();
    for h in old {
        // An entity no handle finds has no image that undo could put back.
        let Some(before) = doc.get_entity_arc(h) else {
            continue;
        };
        let unchanged = candidate
            .get_entity_arc(h)
            .is_some_and(|after| std::sync::Arc::ptr_eq(&before, &after));
        if !unchanged {
            doc.replace_entity_arc(h, before);
        }
    }
    for e in candidate.entities() {
        let h = e.common().handle;
        if doc.get_entity(h).is_none() {
            // This handle is absent by construction; restore records None.
            let Some(image) = candidate.get_entity_arc(h) else {
                continue;
            };
            assert_eq!(doc.restore_entity_arc(image), Some(h));
        }
    }
    *doc = candidate;
}
