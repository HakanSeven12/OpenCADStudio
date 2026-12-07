//! Per-document replacement boundary. Callbacks may edit only the candidate;
//! session registries/global copy maps must not be changed before success.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    storage,
    wire::{self, SavedIfcXrefSnapshotV1},
};
use document::{tables::BlockRecord, xdata::ExtendedDataRecord, Document, EntityType, Handle};

#[derive(Clone, Debug, PartialEq)]
pub struct ReloadGuard {
    block: BlockRecord,
    packet: Option<Vec<u8>>,
    owned: Vec<EntityType>,
    view_tags: Vec<(Handle, Option<ExtendedDataRecord>)>,
}
impl ReloadGuard {
    /// Capture before preparation; an asynchronous result cannot overwrite a
    /// changed target, while unrelated manual drawing edits remain allowed.
    pub fn capture(doc: &Document, key: Handle) -> Result<Self, String> {
        let block = doc
            .block_records
            .iter()
            .find(|b| b.handle == key)
            .ok_or("IFC XREF block is missing")?
            .clone();
        let packet = storage::read_snapshot(doc, key)?
            .as_ref()
            .map(wire::encode_packet)
            .transpose()?;
        let mut owned: Vec<_> = doc
            .entities()
            .filter(|e| e.common().owner_handle == key)
            .cloned()
            .collect();
        owned.sort_by_key(|e| e.common().handle.value());
        let mut view_tags: Vec<_> = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Insert(i) if i.block_name.eq_ignore_ascii_case(&block.name) => Some((
                    i.common.handle,
                    i.common
                        .extended_data
                        .get_record("OPENAEC_IFC_XREF")
                        .cloned(),
                )),
                _ => None,
            })
            .collect();
        view_tags.sort_by_key(|(h, _)| h.value());
        Ok(Self {
            block,
            packet,
            owned,
            view_tags,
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
    wire::encode_packet(packet)?;
    if ReloadGuard::capture(doc, key)? != *expected {
        return Err(
            "IFC reference changed while preparing reload; old accepted state retained".into(),
        );
    }
    let mut candidate = doc.clone();
    let result = replace(&mut candidate)?;
    storage::write_snapshot(&mut candidate, key, packet)?;
    *doc = candidate;
    Ok(result)
}
