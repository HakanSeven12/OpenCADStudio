//! What a plugin's undo step changes outside the entities, when that is only
//! the records the plugin wrote itself.
//!
//! Such a step holds a whole structure snapshot, like every step that changes
//! more than entities. Undo and redo exchange it with the live structure, and
//! [`record_changes`] compares the two at that moment: everything they hold
//! must be equal, apart from what it names. Only then can the step skip the
//! rebuild of the whole drawing and tell plugins exactly what changed.

use document::objects::ObjectType;
use document::tables::VPort;
use document::{Document, EntityType, Handle};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::HashMap;
use std::sync::Arc;

pub(super) type EntityImages = [(Handle, Option<Arc<EntityType>>, Option<Arc<EntityType>>)];
/// Each block with its member list.
type Members = Vec<(Handle, Vec<Handle>)>;

/// The XRecords that differ between two structure snapshots, or `None` when
/// they differ in anything else than
///
/// * XRecords in `written`, and dictionaries in `written` as far as their
///   entries name an object in `written`;
/// * the member list of a layout's block, where `to` takes over the members
///   only `from` has: a plugin writes them outside every step;
/// * members without an entity;
/// * applications only one of them has registered;
/// * the camera of the model views, which `to` then takes over: the view
///   writes it there at any time, and undo does not move the view;
/// * the handle allocator.
///
/// `None` too when a draw order table names an entity that comes or goes: the
/// change journal puts an entity back in the order of its handle. And when an
/// entity changes owner, since both member lists then have to change.
pub(super) fn record_changes(
    from: &mut Document,
    to: &mut Document,
    written: &FxHashMap<Handle, Handle>,
    entities: &EntityImages,
    is_present: impl Fn(Handle) -> bool,
) -> Option<Vec<Handle>> {
    if entities.iter().any(changes_owner) {
        return None;
    }
    let come_or_gone: FxHashSet<Handle> = entities
        .iter()
        .filter(|(_, before, after)| before.is_some() != after.is_some())
        .map(|(handle, _, _)| *handle)
        .collect();
    let from_objects = std::mem::take(&mut from.objects);
    let to_objects = std::mem::take(&mut to.objects);
    let from_members = take_members(from);
    let mut to_members = take_members(to);
    let to_applications = to.app_ids.clone();
    let to_views = to.vports.clone();
    keep_cameras(from, to);
    if same_shared_applications(from, to) {
        to.app_ids = from.app_ids.clone();
    }
    let records = changed_records(&from_objects, &to_objects, written)
        .filter(|_| {
            !draw_order_names(&to_objects, &come_or_gone) && same_but_for_allocator(from, to)
        })
        .filter(|_| {
            let layout_blocks = layout_blocks(&to_objects);
            let joined = joined_members(
                &from_members,
                &to_members,
                &layout_blocks,
                &come_or_gone,
                is_present,
            );
            joined.map(|joined| to_members = joined).is_some()
        });
    to.app_ids = to_applications;
    if records.is_none() {
        to.vports = to_views;
    }
    put_members(from, from_members);
    put_members(to, to_members);
    from.objects = from_objects;
    to.objects = to_objects;
    records
}

fn changes_owner(
    (_, before, after): &(Handle, Option<Arc<EntityType>>, Option<Arc<EntityType>>),
) -> bool {
    let owner = |entity: &Arc<EntityType>| entity.common().owner_handle;
    matches!((before, after), (Some(before), Some(after)) if owner(before) != owner(after))
}

fn changed_records(
    from: &HashMap<Handle, ObjectType>,
    to: &HashMap<Handle, ObjectType>,
    written: &FxHashMap<Handle, Handle>,
) -> Option<Vec<Handle>> {
    let removed = from.keys().filter(|handle| !to.contains_key(handle));
    let mut records = Vec::new();
    for handle in to.keys().chain(removed) {
        let (before, after) = (from.get(handle), to.get(handle));
        if before == after {
            continue;
        }
        if !written.contains_key(handle) {
            return None;
        }
        match (before, after) {
            (None | Some(ObjectType::XRecord(_)), None | Some(ObjectType::XRecord(_))) => {
                records.push(*handle);
            }
            (None, Some(ObjectType::Dictionary(_))) | (Some(ObjectType::Dictionary(_)), None) => {}
            (Some(ObjectType::Dictionary(before)), Some(ObjectType::Dictionary(after))) => {
                let mut rest = before.clone();
                rest.entries.clone_from(&after.entries);
                let kept = |entries: &[(String, Handle)]| -> Vec<(String, Handle)> {
                    let kept = entries
                        .iter()
                        .filter(|(_, target)| !written.contains_key(target));
                    kept.cloned().collect()
                };
                if rest != *after || kept(&before.entries) != kept(&after.entries) {
                    return None;
                }
            }
            _ => return None,
        }
    }
    records.sort_unstable();
    Some(records)
}

fn draw_order_names(objects: &HashMap<Handle, ObjectType>, entities: &FxHashSet<Handle>) -> bool {
    objects.values().any(|object| match object {
        ObjectType::SortEntitiesTable(table) => {
            entities.iter().any(|handle| table.contains(*handle))
        }
        _ => false,
    })
}

fn layout_blocks(objects: &HashMap<Handle, ObjectType>) -> FxHashSet<Handle> {
    objects
        .values()
        .filter_map(|object| match object {
            ObjectType::Layout(layout) => Some(layout.block_record),
            _ => None,
        })
        .collect()
}

fn take_members(document: &mut Document) -> Members {
    document
        .block_records
        .iter_mut()
        .map(|record| (record.handle, std::mem::take(&mut record.entity_handles)))
        .collect()
}

fn put_members(document: &mut Document, members: Members) {
    for (record, (_, members)) in document.block_records.iter_mut().zip(members) {
        record.entity_handles = members;
    }
}

/// The members of each block after the exchange, or `None` when those of a
/// block definition differ.
///
/// A block definition whose members changed has inserts to redraw, so only a
/// layout's block may differ. The order of that list draws nothing: entities
/// lie in the order of their handles or of a draw order table. Undoing an
/// addition leaves its handle in the list, with no entity to it.
fn joined_members(
    from: &Members,
    to: &Members,
    layout_blocks: &FxHashSet<Handle>,
    come_or_gone: &FxHashSet<Handle>,
    is_present: impl Fn(Handle) -> bool,
) -> Option<Members> {
    let exists = |handle: &&Handle| is_present(**handle) || come_or_gone.contains(*handle);
    let joined = |((block, before), (other, after)): (&(_, Vec<_>), &(_, Vec<_>))| {
        if block != other {
            return None;
        }
        let mut members = after.clone();
        if before == after || before.iter().filter(exists).eq(after.iter().filter(exists)) {
            return Some((*block, members));
        }
        if !layout_blocks.contains(block) {
            return None;
        }
        let known: FxHashSet<Handle> = after.iter().copied().collect();
        let own = before.iter().filter(|handle| !known.contains(handle));
        members.extend(own.filter(exists));
        Some((*block, members))
    };
    if from.len() != to.len() {
        return None;
    }
    from.iter().zip(to).map(joined).collect()
}

fn keep_cameras(from: &Document, to: &mut Document) {
    let is_model_view = |view: &VPort| view.name.eq_ignore_ascii_case("*Active");
    let from = from.vports.iter().filter(|view| is_model_view(view));
    let to = to.vports.iter_mut().filter(|view| is_model_view(view));
    for (from, to) in from.zip(to) {
        to.view_target = from.view_target;
        to.view_direction = from.view_direction;
        to.view_center = from.view_center;
        to.view_height = from.view_height;
        to.view_twist = from.view_twist;
        to.aspect_ratio = from.aspect_ratio;
        to.perspective = from.perspective;
        to.lens_length = from.lens_length;
    }
}

/// Registering an application draws nothing, but one that both hold has to be
/// the same.
fn same_shared_applications(from: &Document, to: &Document) -> bool {
    from.app_ids
        .iter()
        .all(|app| to.app_ids.get(&app.name).is_none_or(|other| other == app))
}

fn same_but_for_allocator(from: &Document, to: &Document) -> bool {
    let (low, high) = if from.next_handle() <= to.next_handle() {
        (from, to)
    } else {
        (to, from)
    };
    let mut raised = low.clone();
    super::super::block_editor::normalize_allocation(&mut raised, high.next_handle());
    raised.header.handle_seed = high.header.handle_seed;
    raised == *high
}
