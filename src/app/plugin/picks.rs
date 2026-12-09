//! Object picks answered as references (API v52, stage S09 part 1).
//!
//! A user pick made for a plugin answers an object reference and, where the
//! object has elements, the index of the picked element: the host resolves
//! the picked handle through the kind registry (the same recognition the
//! bounded reads use, `plugin::reads::kind_of_handle`) and, for a kind whose
//! record carries an element collection, names the element under the pick
//! point. The answer rides [`ocs_plugin_api::host::ObjectPickRef`], a new
//! `InteractiveEvent` tail variant the host sends only to plugins whose
//! manifest declares v52 or newer, and only for an object of a registered
//! kind — every other pick stays on the legacy
//! [`ocs_plugin_api::ipc::protocol::InteractiveEvent::ObjectPick`], whose
//! payload keeps its exact bytes.
//!
//! The element index is a slot into the kind's element collection exactly as
//! the bounded reads serve it: for an alignment, the position of the element
//! in the `/civil/elements` list (`entity.get@1`'s answer for the same
//! path); for a TIN surface, the position of the triangle in the decoded
//! triangulation. The geometry a pick tests is the kind's own decode — the
//! same one the reads serve — so no names of particular kinds appear in the
//! generic code: the adapter and the wire see only the resolved reference.

use document::{Document, Handle};

use ocs_plugin_api::host::ObjectPickRef;
use ocs_plugin_api::ipc::protocol::InteractiveEvent;

/// Most triangles one surface pick may examine before it gives up and
/// answers without an element (the boundary's scan cap; a bounded neighborhood
/// read over the same kind is capped the same way). A pick over a larger
/// triangulation names the object but not the triangle.
const MAX_TRIANGLES_EXAMINED: usize = 100_000;

/// The reference a user pick answers: the registry kind of the picked object
/// and, where the kind's record carries an element collection, the slot of
/// the element under the pick point.
pub(crate) struct PickReference {
    /// The kind id ops carry (e.g. `"alignment"`).
    pub kind: &'static str,
    /// The picked element's zero-based slot, where the host can name one.
    pub element: Option<u32>,
}

/// The reference answer for a pick on `handle` at `pt`: `None` when the
/// handle names no entity or object of a registered kind. Pure read over the
/// resident document; it opens no undo scope and records nothing.
pub(crate) fn pick_reference(
    document: &Document,
    handle: Handle,
    pt: [f64; 3],
) -> Option<PickReference> {
    let kind = crate::plugin::reads::kind_of_handle(document, handle)?;
    let data = arch_of(document, handle)?;
    let element = match kind.id {
        // Each kind's element-at-point decode lives beside its own record
        // decode; the kinds the host cannot name an element for answer None.
        "alignment" => alignment_element_at_point(data, pt),
        "tin_surface" => surface_triangle_at_point(data, pt),
        _ => None,
    };
    Some(PickReference {
        kind: kind.id,
        element,
    })
}

/// The interactive event a step is sent: a legacy object pick for a process
/// that declares v52 or newer is upgraded to the reference answer when its
/// handle names a registered kind; every other pick — an older process, an
/// unregistered object — keeps the legacy event, byte for byte.
pub(crate) fn upgrade_pick_event(
    document: &Document,
    api_version: u32,
    event: InteractiveEvent,
) -> InteractiveEvent {
    let InteractiveEvent::ObjectPick { handle, pt } = event else {
        return event;
    };
    if api_version < ocs_plugin_api::API_VERSION {
        return InteractiveEvent::ObjectPick { handle, pt };
    }
    match pick_reference(document, handle, pt) {
        Some(PickReference { kind, element }) => InteractiveEvent::ObjectPickRef(ObjectPickRef {
            handle,
            pt,
            kind: kind.to_owned(),
            element,
        }),
        None => InteractiveEvent::ObjectPick { handle, pt },
    }
}

/// The arch record of the entity `handle` names, for the kinds' own decodes.
/// An object record (the point group's) keeps no element collection, so it
/// answers none.
fn arch_of(
    document: &Document,
    handle: Handle,
) -> Option<&document::classes::arch::ArchEntityData> {
    match document.get_entity(handle) {
        Some(document::EntityType::Extended(entity)) => match &entity.data {
            document::entities::ExtendedEntityData::Arch(data) => Some(data),
            _ => None,
        },
        _ => None,
    }
}

/// The alignment element under `pt`: the element whose solved geometry the
/// pick point lies nearest to. The elements are walked in station order —
/// the same walk `app::civil`'s station math uses — and each element's slot
/// is its position in the `/civil/elements` list the reads serve, so a
/// plugin can index the collection it already read.
fn alignment_element_at_point(
    data: &document::classes::arch::ArchEntityData,
    pt: [f64; 3],
) -> Option<u32> {
    use document::classes::civil as c3d;
    let elements = data.alignment_elements()?;
    let pieces = data.alignment_pieces();
    // Walk the chain in station order, giving each element the pieces it
    // solved into (a spiral-curve-spiral solves into three, every other
    // element into one).
    let mut best: Option<(f64, u32)> = None;
    let mut used = 0usize;
    let mut at = elements.iter().find(|e| e.previous == 0);
    while let Some(element) = at {
        let n = if matches!(
            element.kind,
            c3d::AlignmentElementKind::FreeSpiralCurveSpiral { .. }
        ) {
            3
        } else {
            1
        };
        let own = pieces.get(used..used + n)?;
        used += n;
        let slot = elements
            .iter()
            .position(|e| e.id == element.id)
            .filter(|slot| *slot <= u32::MAX as usize)? as u32;
        for (_, points) in own {
            for window in points.windows(2) {
                let d = segment_distance(pt, window[0], window[1]);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, slot));
                }
            }
        }
        at = (element.next != 0)
            .then(|| elements.iter().find(|x| x.id == element.next))
            .flatten();
    }
    best.map(|(_, slot)| slot)
}

/// The surface triangle under `pt`: the first visible triangle of the decoded
/// triangulation whose XY contains the pick point (a TIN does not overlap
/// itself, so the first hit is the one the cursor is on). The scan is capped:
/// a pick over a larger triangulation answers without an element.
fn surface_triangle_at_point(
    data: &document::classes::arch::ArchEntityData,
    pt: [f64; 3],
) -> Option<u32> {
    let surface = data.tin_surface().or_else(|| data.tin_snapshot())?;
    for (index, triangle) in surface
        .triangles
        .iter()
        .take(MAX_TRIANGLES_EXAMINED)
        .enumerate()
    {
        if !triangle.is_visible() {
            continue;
        }
        let mut corners = [[0.0f64; 2]; 3];
        let mut complete = true;
        for (corner, vertex_index) in corners.iter_mut().zip(triangle.vertices) {
            let Some(vertex) = surface.vertices.get(vertex_index as usize) else {
                complete = false;
                break;
            };
            *corner = [vertex.position.x, vertex.position.y];
        }
        if complete && point_in_triangle(pt, corners) {
            return u32::try_from(index).ok();
        }
    }
    None
}

/// Squared distance from `pt` to the segment `a`-`b` in XY (the pick plane).
fn segment_distance(pt: [f64; 3], a: document::types::Vector2, b: document::types::Vector2) -> f64 {
    let (px, py) = (pt[0], pt[1]);
    let (ax, ay) = (a.x, a.y);
    let (bx, by) = (b.x, b.y);
    let (dx, dy) = (bx - ax, by - ay);
    let length_sq = dx * dx + dy * dy;
    let t = if length_sq <= f64::EPSILON {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / length_sq).clamp(0.0, 1.0)
    };
    let (cx, cy) = (ax + t * dx, ay + t * dy);
    let (ex, ey) = (px - cx, py - cy);
    ex * ex + ey * ey
}

/// Whether `pt`'s XY lies inside the triangle `corners` (edge-inclusive, so a
/// pick on a shared edge names the triangle found first).
fn point_in_triangle(pt: [f64; 3], corners: [[f64; 2]; 3]) -> bool {
    let (px, py) = (pt[0], pt[1]);
    let mut sign = 0.0f64;
    for index in 0..3 {
        let [ax, ay] = corners[index];
        let [bx, by] = corners[(index + 1) % 3];
        let cross = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
        if cross == 0.0 {
            continue;
        }
        let current = cross.signum();
        if sign == 0.0 {
            sign = current;
        } else if current != sign {
            return false;
        }
    }
    true
}

/// The world point a grip's reference anchor names (API v52, stage S09
/// part 2). The path must be one of the kind's catalog `/civil` paths; the
/// value is decoded through the same bounded read decode the reads serve,
/// and must be a point — `[x, y]` or `[x, y, z]` of finite numbers — or,
/// with a slot, that slot's entry of a list value, where an entry that
/// carries a `point` field (an alignment geometry point) uses it. Every
/// refusal names a reason.
pub(crate) fn resolve_grip_reference(
    document: &Document,
    reference: &ocs_plugin_api::host::PluginGripRef,
) -> Result<[f64; 3], String> {
    use ocs_plugin_api::ops::clip_text;
    let ocs_plugin_api::host::PluginGripRef {
        kind,
        handle,
        path,
        slot,
    } = reference;
    let Some(kind) = crate::plugin::kinds::find_kind(kind) else {
        return Err(format!(
            "the grip's reference names kind {:?}, which the registry does not serve",
            clip_text(kind)
        ));
    };
    let served = crate::plugin::reads::kind_of_handle(document, *handle)
        .map(|served| served.id)
        .unwrap_or("");
    if served != kind.id {
        return Err(format!(
            "the grip's reference names kind {:?}, but handle {:X} is of kind {:?}",
            kind.id,
            handle.value(),
            served
        ));
    }
    if !kind.civil.iter().any(|param| param.path == path.as_str()) {
        return Err(format!(
            "the grip's reference path {:?} is not in the {:?} catalog",
            clip_text(path),
            kind.id
        ));
    }
    let answer = crate::app::civil_values(document, *handle, kind.id, std::slice::from_ref(path));
    let value = answer
        .into_iter()
        .next()
        .ok_or_else(|| format!("the path {:?} decodes to no value", clip_text(path)))?;
    let entry = match slot {
        None => value,
        Some(slot) => {
            let list = value.as_array().ok_or_else(|| {
                format!(
                    "the path {:?} holds no list, so the grip's slot does not apply",
                    clip_text(path)
                )
            })?;
            list.get(*slot as usize).cloned().ok_or_else(|| {
                format!(
                    "the path {:?} holds {} entries; the grip's slot {} is outside",
                    clip_text(path),
                    list.len(),
                    slot
                )
            })?
        }
    };
    point_of_value(&entry)
        .ok_or_else(|| "the grip's reference entry is not a point of finite numbers".to_owned())
}

/// The `[x, y, z]` a catalog value entry carries: a point array, an
/// `{x, y(, z)}` object, or an object with a `point` field of either shape
/// (an alignment geometry point). `None` for anything else.
fn point_of_value(value: &serde_json::Value) -> Option<[f64; 3]> {
    let point = value
        .get("point")
        .filter(|_| value.is_object())
        .unwrap_or(value);
    if let Some(numbers) = point.as_array() {
        if numbers.len() < 2 || numbers.len() > 3 {
            return None;
        }
        let mut out = [0.0; 3];
        for (index, number) in numbers.iter().enumerate() {
            let number = number.as_f64()?;
            if !number.is_finite() {
                return None;
            }
            out[index] = number;
        }
        return Some(out);
    }
    if point.is_object() {
        let mut out = [0.0; 3];
        for (axis, index) in [("x", 0usize), ("y", 1), ("z", 2)] {
            let Some(number) = point.get(axis).and_then(serde_json::Value::as_f64) else {
                if index >= 2 {
                    break;
                }
                return None;
            };
            if !number.is_finite() {
                return None;
            }
            out[index] = number;
        }
        return Some(out);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pick the host cannot answer as a reference keeps the legacy event:
    /// an older process, and a v52 process whose pick names no registered
    /// kind, are both sent exactly the legacy bytes' variant.
    #[test]
    fn a_pick_outside_the_registry_keeps_the_legacy_event() {
        let mut document = Document::default();
        let line = document
            .add_entity(document::EntityType::Line(
                document::entities::Line::from_points(
                    document::types::Vector3::new(0.0, 0.0, 0.0),
                    document::types::Vector3::new(10.0, 0.0, 0.0),
                ),
            ))
            .expect("the line is added");
        let event = InteractiveEvent::ObjectPick {
            handle: line,
            pt: [5.0, 0.0, 0.0],
        };
        let upgraded = upgrade_pick_event(&document, ocs_plugin_api::API_VERSION, event.clone());
        assert!(matches!(upgraded, InteractiveEvent::ObjectPick { .. }));
        // An older declaration always keeps the legacy event.
        let upgraded = upgrade_pick_event(&document, ocs_plugin_api::API_VERSION - 1, event);
        assert!(matches!(upgraded, InteractiveEvent::ObjectPick { .. }));
    }
}
