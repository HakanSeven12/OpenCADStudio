//! Per-tab proof for retaining a fully materialized current IFC reference.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::{runtime, staging, storage, storage::InstalledSnapshot};
use crate::io::xref::{resolve_path, XrefInfo, XrefStatus};
use bim_drawing::input::ProjectionProfile;
use document::{Document, EntityType, Handle};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};

#[derive(Default, Clone)]
pub struct ReloadCache {
    projections: HashMap<Handle, Projection>,
}

#[derive(Clone)]
struct Projection {
    path: PathBuf,
    view: super::super::View,
    checksum: String,
    source_digest: String,
    copies: LiveCopies,
}

impl ReloadCache {
    pub fn restrict_to(&mut self, keys: &rustc_hash::FxHashSet<Handle>) {
        self.projections.retain(|key, _| keys.contains(key));
    }

    /// Seed only from the results of a successful materialization in this tab.
    pub fn remember(&mut self, doc: &Document, infos: &[XrefInfo]) {
        let views = super::super::view_requests(doc);
        self.projections.retain(|key, _| views.contains_key(key));
        for info in infos {
            let Some(block) = doc.block_records.get(&info.name) else {
                continue;
            };
            let key = block.handle;
            self.projections.remove(&key);
            if info.status != XrefStatus::Loaded || block.flags.is_xref_unloaded {
                continue;
            }
            let Some(Ok(view)) = views.get(&key) else {
                continue;
            };
            if view.profile != ProjectionProfile::Current
                || view.accepted_generation != Some(4)
                || view.token.is_none()
            {
                continue;
            }
            if let Some(receipt) = &info.ifc_receipt {
                if receipt.block == key
                    && Some(&receipt.token) == view.token.as_ref()
                    && receipt.project == view.project
                    && receipt.storey == view.storey
                    && receipt.cut == view.cut
                    && receipt.depth == view.depth
                {
                    self.projections.insert(
                        key,
                        Projection {
                            path: PathBuf::from(&info.path),
                            view: view.clone(),
                            checksum: receipt.checksum.clone(),
                            source_digest: receipt.source_digest.clone(),
                            copies: receipt.copies.clone(),
                        },
                    );
                }
                continue;
            }
            if let Ok(verified) = storage::verify_installation(doc, key) {
                self.seed(doc, view, PathBuf::from(&info.path), verified);
            }
        }
    }

    pub fn remember_attached(&mut self, doc: &Document, base: &Path, verified: InstalledSnapshot) {
        let key = verified.key;
        self.projections.remove(&key);
        let Some(block) = doc.block_records.iter().find(|b| b.handle == key) else {
            return;
        };
        let Some(path) = resolve_path(&block.xref_path, base) else {
            return;
        };
        let Some(Ok(view)) = super::super::view_requests(doc).remove(&key) else {
            return;
        };
        if block.flags.is_xref_unloaded
            || view.profile != ProjectionProfile::Current
            || view.accepted_generation != Some(4)
            || view.token.is_none()
        {
            return;
        }
        self.seed(doc, &view, path, verified);
    }

    fn seed(
        &mut self,
        doc: &Document,
        view: &super::super::View,
        path: PathBuf,
        verified: InstalledSnapshot,
    ) {
        let InstalledSnapshot {
            key,
            packet,
            checksum,
        } = verified;
        if Some(packet.token.as_str()) != view.token.as_deref()
            || packet.view.context.generation.semantics.revision != "4"
            || packet.view.context.view.depth_metres != view.depth
            || staging::validate_loaded_copies(doc, key, &packet).is_err()
        {
            return;
        }
        let Some(copies) = live_copies(doc, key, packet.source_handles.len()) else {
            return;
        };
        self.projections.insert(
            key,
            Projection {
                path,
                view: view.clone(),
                checksum,
                source_digest: packet.source_digest,
                copies,
            },
        );
    }

    pub fn unchanged(&self, doc: &Document, base: &Path) -> HashSet<Handle> {
        let views = super::super::view_requests(doc);
        self.projections
            .iter()
            .filter_map(|(&key, proof)| {
                let view = views.get(&key)?.as_ref().ok()?;
                let block = doc.block_records.iter().find(|block| block.handle == key)?;
                if view != &proof.view
                    || block.flags.is_xref_unloaded
                    || super::super::reload_policy::choice(doc, key).ok()?
                        == Some(super::super::reload_policy::Choice::Legacy)
                    || doc
                        .entities()
                        .filter(|entity| entity.common().owner_handle == key)
                        .count()
                        != proof.copies.len()
                    || !proof.copies.iter().all(|(handle, original)| {
                        original
                            .upgrade()
                            .zip(doc.get_entity_arc(*handle))
                            .is_some_and(|(previous, current)| Arc::ptr_eq(&previous, &current))
                    })
                    || !super::super::unresolved_dimensions(doc, Some(key)).is_empty()
                {
                    return None;
                }
                let record = storage::read_stored_snapshot(doc, key).ok()??;
                if record.checksum != proof.checksum
                    || Some(record.token.as_str()) != view.token.as_deref()
                {
                    return None;
                }
                let path = resolve_path(&block.xref_path, base)?;
                if path != proof.path {
                    return None;
                }
                let stamp = crate::io::edit_lock::FileFingerprint::capture(&path).ok()?;
                let hash = crate::io::stable_sha256_file(&path, Some(&stamp))?;
                (hash == proof.source_digest).then_some(key)
            })
            .collect()
    }
}

/// The entities one reference brought in, held only as long as the drawing
/// holds them.
type LiveCopies = Arc<[(Handle, Weak<EntityType>)]>;

fn live_copies(doc: &Document, key: Handle, expected: usize) -> Option<LiveCopies> {
    let copies: Vec<_> = doc
        .entities()
        .filter(|entity| entity.common().owner_handle == key)
        .filter_map(|entity| {
            let handle = entity.common().handle;
            let arc = doc.get_entity_arc(handle)?;
            Some((handle, Arc::downgrade(&arc)))
        })
        .collect();
    if copies.is_empty() || copies.len() != expected {
        return None;
    }

    Some(copies.into())
}

/// Called directly after the guarded commit, while the verified packet is
/// still available. Avoid reparsing the entire drawing on the UI thread.
pub(in crate::io::xref) fn receipt(
    doc: &Document,
    key: Handle,
    pending: &runtime::PendingReload,
) -> Option<Arc<crate::entities::xref_info::IfcMergeReceipt>> {
    let packet = &pending.packet;
    let view = &pending.view;
    // Bootstrap and first placement may have retired keys after staging.
    if pending.bootstrap
        || pending.baseline.is_none()
        || view.profile != ProjectionProfile::Current
        || view.accepted_generation != Some(4)
        || Some(&packet.token) != view.token.as_ref()
        || packet.view.context.generation.semantics.revision != "4"
        || packet.view.context.view.depth_metres != view.depth
    {
        return None;
    }
    staging::validate_loaded_copies(doc, key, packet).ok()?;
    let record = storage::read_stored_snapshot(doc, key).ok()??;
    if record.token != packet.token {
        return None;
    }
    Some(Arc::new(crate::entities::xref_info::IfcMergeReceipt {
        block: key,
        token: record.token,
        project: view.project.clone(),
        storey: view.storey.clone(),
        cut: view.cut,
        depth: view.depth,
        checksum: record.checksum,
        source_digest: packet.source_digest.clone(),
        copies: live_copies(doc, key, packet.source_handles.len())?,
    }))
}
