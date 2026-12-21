//! Host drawing persistence for IFC comparison snapshots. All state is per
//! document/block; source handles in JSON are not host object pointers.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::wire::{decode_packet, encode_packet, SavedIfcXrefSnapshotV1, MAX_PACKET_BYTES};
use document::{
    objects::{Dictionary, ObjectType, XRecord, XRecordEntry},
    Document, Handle,
};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub const DICTIONARY_NAME: &str = "OPENAEC_IFC_XREF_CONTINUITY";
const MAX_CHUNKS: usize = MAX_PACKET_BYTES / 237 + 2;
#[derive(Clone)]
struct Entry {
    key: String,
    handle: Handle,
    block: Handle,
}
fn token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}
fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn root(doc: &Document) -> Result<&Dictionary, String> {
    match doc.objects.get(&doc.header.named_objects_dict_handle) {
        Some(ObjectType::Dictionary(d)) if d.handle == doc.header.named_objects_dict_handle => {
            Ok(d)
        }
        _ => Err("Missing or damaged drawing dictionary".into()),
    }
}
fn index(doc: &Document) -> Result<Option<(Handle, Vec<Entry>)>, String> {
    let r = root(doc)?;
    let targets: Vec<_> = r
        .entries
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case(DICTIONARY_NAME))
        .collect();
    if targets.len() > 1 {
        return Err("Duplicate IFC continuity dictionary".into());
    }
    let Some((_, handle)) = targets.first().copied() else {
        return Ok(None);
    };
    let Some(ObjectType::Dictionary(d)) = doc.objects.get(handle) else {
        return Err("IFC continuity metadata is not a dictionary".into());
    };
    if d.handle != *handle || d.owner != r.handle {
        return Err("Invalid IFC continuity dictionary owner".into());
    }
    let mut keys = HashSet::new();
    let mut blocks = HashSet::new();
    let mut records = HashSet::new();
    let mut entries = vec![];
    for (key, handle) in &d.entries {
        if !token(key) || !keys.insert(key.to_ascii_lowercase()) || !records.insert(*handle) {
            return Err("Duplicate or invalid IFC continuity entry".into());
        }
        let Some(ObjectType::XRecord(record)) = doc.objects.get(handle) else {
            return Err("Missing IFC continuity record".into());
        };
        if record.handle != *handle
            || record.owner != d.handle
            || record.entries.len() < 6
            || record.entries[0].code != 90
            || record.entries[0].value.as_i32() != Some(1)
        {
            return Err("Unsupported or damaged IFC continuity record".into());
        }
        if record.entries[1].code != 330
            || record.entries[2].code != 1
            || record.entries[2].value.as_string() != Some(key.as_str())
        {
            return Err("Invalid IFC continuity scope binding".into());
        }
        let block = record.entries[1]
            .value
            .as_handle()
            .filter(|h| *h != Handle::NULL)
            .ok_or("Missing IFC block binding")?;
        if !blocks.insert(block) {
            return Err("Several IFC packets bind the same block".into());
        }
        entries.push(Entry {
            key: key.clone(),
            handle: *handle,
            block,
        });
    }
    Ok(Some((*handle, entries)))
}
fn block(doc: &Document, key: Handle) -> Result<(), String> {
    let matches: Vec<_> = doc
        .block_records
        .iter()
        .filter(|b| b.handle == key)
        .collect();
    let [b] = matches.as_slice() else {
        return Err("Missing or ambiguous IFC XREF block".into());
    };
    if !(b.flags.is_xref || b.flags.is_xref_overlay)
        || !std::path::Path::new(&b.xref_path)
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("ifc"))
    {
        return Err("Continuity metadata requires an IFC XREF block".into());
    }
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StoredSnapshot {
    pub(super) token: String,
    bytes: Vec<u8>,
    pub(super) checksum: String,
}

impl StoredSnapshot {
    pub(super) fn decode(&self) -> Result<SavedIfcXrefSnapshotV1, String> {
        let packet = decode_packet(&self.bytes)?;
        if packet.token != self.token {
            return Err("IFC packet token does not match the drawing binding".into());
        }
        Ok(packet)
    }
}

fn read_record(doc: &Document, entry: &Entry) -> Result<StoredSnapshot, String> {
    let Some(ObjectType::XRecord(record)) = doc.objects.get(&entry.handle) else {
        return Err("Missing IFC continuity record".into());
    };
    let e = &record.entries;
    if e[3].code != 91 || e[4].code != 92 || e[5].code != 1 {
        return Err("Invalid IFC snapshot header".into());
    }
    let length = usize::try_from(
        e[3].value
            .as_i32()
            .ok_or("Invalid IFC snapshot byte count")?,
    )
    .map_err(|_| "Invalid IFC snapshot byte count")?;
    let count = usize::try_from(
        e[4].value
            .as_i32()
            .ok_or("Invalid IFC snapshot chunk count")?,
    )
    .map_err(|_| "Invalid IFC snapshot chunk count")?;
    if length == 0
        || length > MAX_PACKET_BYTES
        || count == 0
        || count > MAX_CHUNKS
        || e.len() != 6 + count
    {
        return Err("Truncated, duplicated or oversized IFC snapshot".into());
    }
    let expected = e[5]
        .value
        .as_string()
        .ok_or("Missing IFC snapshot digest")?;
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid IFC snapshot digest".into());
    }
    let mut actual = 0usize;
    for chunk in &e[6..] {
        let s = chunk
            .value
            .as_string()
            .ok_or("Invalid IFC snapshot chunk")?;
        if chunk.code != 1 || s.is_empty() || s.len() > 240 {
            return Err("Invalid IFC snapshot chunk".into());
        }
        actual = actual
            .checked_add(s.len())
            .ok_or("IFC snapshot byte count overflow")?;
        if actual > length {
            return Err("IFC snapshot byte count mismatch".into());
        }
    }
    if actual != length {
        return Err("IFC snapshot byte count mismatch".into());
    }
    let mut bytes = Vec::with_capacity(length);
    for chunk in &e[6..] {
        bytes.extend_from_slice(chunk.value.as_string().unwrap().as_bytes());
    }
    if digest(&bytes) != expected {
        return Err("IFC snapshot checksum mismatch".into());
    }
    Ok(StoredSnapshot {
        token: entry.key.clone(),
        bytes,
        checksum: expected.to_owned(),
    })
}

pub(super) fn read_stored_snapshot(
    doc: &Document,
    key: Handle,
) -> Result<Option<StoredSnapshot>, String> {
    block(doc, key)?;
    let Some((_, entries)) = index(doc)? else {
        return Ok(None);
    };
    entries
        .iter()
        .find(|e| e.block == key)
        .map(|e| read_record(doc, e))
        .transpose()
}
pub struct InstalledSnapshot {
    pub(in super::super) key: Handle,
    pub(in super::super) packet: super::wire::SavedIfcXrefSnapshotV1,
    pub(super) checksum: String,
}

/// Check the installed snapshot once. The proof stays local to the command
/// until the INSERT and its tracked view tag have actually been committed.
pub fn verify_installation(doc: &Document, key: Handle) -> Result<InstalledSnapshot, String> {
    let record =
        read_stored_snapshot(doc, key)?.ok_or("IFC reference projection could not be installed")?;
    Ok(InstalledSnapshot {
        key,
        packet: record.decode()?,
        checksum: record.checksum,
    })
}

pub fn read_snapshot(
    doc: &Document,
    key: Handle,
) -> Result<Option<SavedIfcXrefSnapshotV1>, String> {
    read_stored_snapshot(doc, key)?
        .as_ref()
        .map(StoredSnapshot::decode)
        .transpose()
}

pub fn write_snapshot(
    doc: &mut Document,
    key: Handle,
    packet: &SavedIfcXrefSnapshotV1,
) -> Result<(), String> {
    let previous = read_stored_snapshot(doc, key)?;
    if let Some(record) = &previous {
        record.decode()?;
    }
    let mut candidate = doc.clone();
    write_candidate(&mut candidate, key, packet, previous.as_ref())?;
    *doc = candidate;
    Ok(())
}

/// The expected record was semantically decoded when its reload guard was
/// captured. Compare the exact checked bytes before replacing it.
/// Only call on a private candidate that will be discarded on any error.
pub(super) fn write_candidate(
    candidate: &mut Document,
    key: Handle,
    packet: &SavedIfcXrefSnapshotV1,
    expected: Option<&StoredSnapshot>,
) -> Result<StoredSnapshot, String> {
    let doc=&*candidate;
    block(doc, key)?;
    if !token(&packet.token) {
        return Err("Invalid IFC XREF token".into());
    }
    let bytes = encode_packet(packet)?;
    let prior = index(doc)?;
    let previous = prior
        .as_ref()
        .and_then(|(_, entries)| entries.iter().find(|e| e.block == key));
    if let Some((_, entries)) = &prior {
        if entries
            .iter()
            .any(|e| e.key.eq_ignore_ascii_case(&packet.token) && e.block != key)
            || previous.is_some_and(|e| e.key != packet.token)
        {
            return Err("IFC snapshot scope already belongs to another view".into());
        }
    }
    let actual = previous.map(|entry| read_record(doc, entry)).transpose()?;
    if actual.as_ref() != expected {
        return Err("IFC snapshot changed before replacement".into());
    }
    // The surrounding transaction already owns the rollback boundary.
    let dictionary = match &prior {
        Some((h, _)) => *h,
        None => {
            let h = candidate.allocate_handle();
            let mut d = Dictionary::new();
            d.handle = h;
            d.owner = candidate.header.named_objects_dict_handle;
            candidate.objects.insert(h, ObjectType::Dictionary(d));
            let root_handle = candidate.header.named_objects_dict_handle;
            let Some(ObjectType::Dictionary(root)) = candidate.objects.get_mut(&root_handle) else {
                return Err("Missing drawing dictionary".into());
            };
            root.add_entry(DICTIONARY_NAME, h);
            h
        }
    };
    let handle = previous
        .map(|e| e.handle)
        .unwrap_or_else(|| candidate.allocate_handle());
    let mut record = XRecord::named(&packet.token);
    record.handle = handle;
    record.owner = dictionary;
    let mut remaining = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    let mut chunks = vec![];
    while !remaining.is_empty() {
        let end = remaining.floor_char_boundary(240.min(remaining.len()));
        chunks.push(remaining[..end].to_owned());
        remaining = &remaining[end..];
    }
    record.entries = vec![
        XRecordEntry::int32(90, 1),
        XRecordEntry::handle(330, key),
        XRecordEntry::string(1, &packet.token),
        XRecordEntry::int32(91, bytes.len() as i32),
        XRecordEntry::int32(92, chunks.len() as i32),
        XRecordEntry::string(1, digest(&bytes)),
    ];
    record
        .entries
        .extend(chunks.into_iter().map(|s| XRecordEntry::string(1, s)));
    record.synchronize_object_references();
    candidate
        .objects
        .insert(handle, ObjectType::XRecord(record));
    if previous.is_none() {
        let Some(ObjectType::Dictionary(d)) = candidate.objects.get_mut(&dictionary) else {
            return Err("Missing IFC dictionary".into());
        };
        d.add_entry(&packet.token, handle);
    }
    // encode_packet already validated the input. Verify the installed binding,
    // checksum and exact payload without rebuilding the entire comparison graph.
    let installed =
        read_stored_snapshot(candidate, key)?.ok_or("IFC snapshot was not installed")?;
    if installed.token != packet.token || installed.bytes != bytes {
        return Err("Installed IFC snapshot differs from its validated payload".into());
    }
    Ok(installed)
}

// A browser attach has no native reload cache to fill. Compare the final record
// byte for byte with the validated candidate instead of decoding its whole graph
// a second time. This proof is never used for existing drawings or reload.
#[cfg(target_arch="wasm32")]
#[derive(Debug,Clone,Default)]
pub struct AttachProof(std::sync::Arc<std::sync::OnceLock<(Handle,StoredSnapshot)>>);

#[cfg(target_arch="wasm32")]
impl AttachProof {
    pub(super) fn record(&self, key:Handle, stored:StoredSnapshot)->Result<(),String>{
        self.0.set((key,stored)).map_err(|_|"Duplicate IFC installation".into())
    }
    pub fn verify(&self,doc:&Document,key:Handle)->Result<(),String>{
        let (expected,record)=self.0.get().ok_or("IFC attachment was not installed")?;
        if key!=*expected || read_stored_snapshot(doc,key)?.as_ref()!=Some(record) {
            return Err("Installed IFC reference differs from its verified candidate".into())
        }
        Ok(())
    }
}

pub fn remove_snapshot(doc: &mut Document, key: Handle) -> Result<(), String> {
    let Some((dictionary, entries)) = index(doc)? else {
        return Ok(());
    };
    let Some(entry) = entries.iter().find(|e| e.block == key) else {
        return Ok(());
    };
    read_record(doc, entry)?.decode()?;
    let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&dictionary) else {
        return Err("Missing IFC dictionary".into());
    };
    d.entries.retain(|(_, h)| *h != entry.handle);
    doc.objects.remove(&entry.handle);
    Ok(())
}
