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
//! triangulation. The geometry a pick tests is the kind's own decode,
//! registered beside the kind in the kind registry (an "element at a point"
//! resolver, none by default), so no names of particular kinds appear in the
//! generic code: the generic path asks the registry and sees only the
//! handle, the kind id, the point and the element index, and the adapter and
//! the wire see only the resolved reference.

use document::{Document, Handle};

use ocs_plugin_api::host::ObjectPickRef;
use ocs_plugin_api::ipc::protocol::InteractiveEvent;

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
    // The element naming is the kind's own decode, served through the
    // registry: this generic path sees only the handle, the kind id, the
    // point and the element slot.
    let element = (kind.element_at_point)(data, pt);
    Some(PickReference {
        kind: kind.id,
        element,
    })
}

/// The plugin API version that added the object pick answered as a
/// reference: every later version keeps it.
const OBJECT_PICK_REF_API: u32 = 52;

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
    if api_version < OBJECT_PICK_REF_API {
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

/// The arch record of the entity `handle` names, handed to the kind's
/// element resolver. An object record (the point group's) keeps no element
/// collection, so it answers no element.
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
        // A declaration older than v52 always keeps the legacy event.
        let upgraded = upgrade_pick_event(&document, OBJECT_PICK_REF_API - 1, event);
        assert!(matches!(upgraded, InteractiveEvent::ObjectPick { .. }));
    }
}
