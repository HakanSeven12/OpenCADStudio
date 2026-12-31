//! The 3D faces among the wires of a view.

use super::*;

/// Whether a wire belongs to a Face3D entity, by document handle lookup —
/// so no changes to WireModel are needed.
#[allow(dead_code)]
fn is_face3d_wire(w: &WireModel, document: &document::Document) -> bool {
    w.name
        .parse::<u64>()
        .ok()
        .and_then(|v| document.get_entity(Handle::new(v)))
        .map(|e| matches!(e, EntityType::Face3D(_)))
        .unwrap_or(false)
}

/// The visible edges of a 3D face as one run of points, a NaN point between
/// edges that do not join (a hidden edge, or a triangle's repeated corner).
pub(super) fn face3d_edge_points(face: &document::entities::Face3D) -> Vec<[f64; 3]> {
    let corners = [
        face.first_corner,
        face.second_corner,
        face.third_corner,
        face.fourth_corner,
    ]
    .map(|corner| [corner.x, corner.y, corner.z]);
    let flags = &face.invisible_edges;
    let hidden = [
        flags.is_first_invisible(),
        flags.is_second_invisible(),
        flags.is_third_invisible(),
        flags.is_fourth_invisible(),
    ];
    let mut points: Vec<[f64; 3]> = Vec::with_capacity(8);
    for edge in 0..4 {
        let (from, to) = (corners[edge], corners[(edge + 1) % 4]);
        if hidden[edge] || from == to {
            continue;
        }
        if points.last() != Some(&from) {
            if !points.is_empty() {
                points.push([f64::NAN; 3]);
            }
            points.push(from);
        }
        points.push(to);
    }
    points
}

/// Partition a wire list into (face3d_wires, other_wires).
///
/// O(N) per geometry epoch — acceptable since it runs once per epoch.
#[allow(dead_code)]
pub(super) fn split_face3d_wires(
    wires: &[WireModel],
    document: &document::Document,
) -> (Vec<WireModel>, Vec<WireModel>) {
    let face3d_handles: rustc_hash::FxHashSet<u64> = document
        .entities()
        .filter_map(|e| match e {
            EntityType::Face3D(f) => Some(f.common.handle.value()),
            _ => None,
        })
        .collect();
    split_face3d_wires_with_handles(wires, &face3d_handles)
}

/// Partition a wire list into (face3d_wires, other_wires) using pre-indexed Face3D handle values.
pub(in crate::scene) fn split_face3d_wires_with_handles(
    wires: &[WireModel],
    face3d_handles: &rustc_hash::FxHashSet<u64>,
) -> (Vec<WireModel>, Vec<WireModel>) {
    let (faces, others, _) = split_face3d_wires_with_slots(wires, face3d_handles);
    (faces, others)
}

pub(super) fn split_face3d_wires_with_slots(
    wires: &[WireModel],
    face3d_handles: &rustc_hash::FxHashSet<u64>,
) -> (Vec<WireModel>, Vec<WireModel>, Vec<usize>) {
    let mut face3d = Vec::new();
    let mut others = Vec::with_capacity(wires.len());
    let mut face_slots = Vec::new();
    for (index, w) in wires.iter().enumerate() {
        let is_face = if face3d_handles.is_empty() {
            false
        } else {
            w.name
                .parse::<u64>()
                .ok()
                .is_some_and(|v| face3d_handles.contains(&v))
        };
        if is_face {
            face_slots.push(index);
            face3d.push(w.clone());
        } else {
            others.push(w.clone());
        }
    }
    (face3d, others, face_slots)
}

/// Apply a single resident edit to the cached non-face partition. The source
/// range determines the exact splice; its face positions give the corresponding
/// offset without scanning either the document or the complete wire set.
pub(super) fn patch_face3d_split(
    previous: crate::scene::FaceWireSplit,
    source: &[WireModel],
    patch: &crate::scene::WireGpuPatch,
) -> Option<crate::scene::FaceWireSplit> {
    if patch.face_pass_changed || patch.rebuild_handle_index || patch.changes.len() != 1 {
        return None;
    }
    let [edit] = patch.index_edits.as_slice() else {
        return None;
    };
    let (faces, others, mut slots) = previous;
    let mut updated = others?;
    let old_end = edit.start.checked_add(edit.old_len)?;
    let new_end = edit.start.checked_add(edit.new_len)?;
    let previous_len = updated.len().checked_add(slots.len())?;
    if previous_len.checked_sub(edit.old_len)?.checked_add(edit.new_len)? != source.len()
        || old_end > previous_len
        || slots.partition_point(|&slot| slot < old_end) != slots.partition_point(|&slot| slot < edit.start)
    {
        return None;
    }
    let before = slots.partition_point(|&slot| slot < edit.start);
    let drawn_start = edit.start.checked_sub(before)?;
    let drawn_end = drawn_start.checked_add(edit.old_len)?;
    let new_run = source.get(edit.start..new_end)?;
    if drawn_end > updated.len() {
        return None;
    }
    // The old Arc may still be referenced by another viewport. Existing wire
    // geometry remains shared, while only the changed run is replaced.
    Arc::make_mut(&mut updated).splice(drawn_start..drawn_end, new_run.iter().cloned());
    if edit.old_len != edit.new_len && before < slots.len() {
        for slot in &mut Arc::make_mut(&mut slots)[before..] {
            *slot = (*slot - edit.old_len) + edit.new_len;
        }
    }
    Some((faces, Some(updated), slots))
}
