//! Saved INSERT evaluation: definition geometry stays immutable; parameter
//! values live in the native per-reference AppDataCache.
use super::*;
use document::objects::{Dictionary, XRecord, XRecordEntry, XRecordValue};

pub(super) fn entry(
    doc: &Document,
    owner: Handle,
    key: &str,
) -> Result<Option<Handle>, &'static str> {
    let Some(ObjectType::Dictionary(d)) = doc.objects.get(&owner) else {
        return Err("The reference contains an invalid parameter dictionary.");
    };
    Ok(d.entries
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, h)| *h))
}

pub(super) fn cache(
    doc: &Document,
    insert: Handle,
    id: i32,
) -> Result<Option<Handle>, &'static str> {
    let Some(mut owner) = doc.extension_dictionary_handle(insert) else {
        return Ok(None);
    };
    if doc.object_owner(owner) != Some(insert) {
        return Err("The reference parameter dictionary has an invalid owner.");
    }
    for key in [
        "AcDbBlockRepresentation",
        "AppDataCache",
        "ACAD_ENHANCEDBLOCKDATA",
    ] {
        let Some(next) = entry(doc, owner, key)? else {
            return Ok(None);
        };
        if doc.object_owner(next) != Some(owner) {
            return Err("The reference parameter dictionary has an invalid owner.");
        }
        owner = next;
    }
    let result = entry(doc, owner, &id.to_string())?;
    if result.is_some_and(|handle| doc.object_owner(handle) != Some(owner)) {
        return Err("The reference parameter record has an invalid owner.");
    }
    Ok(result)
}

pub(super) fn remove_cache(
    doc: &mut Document,
    insert: Handle,
    id: i32,
) -> Result<(), &'static str> {
    let Some(handle) = cache(doc, insert, id)? else {
        return Ok(());
    };
    let Some(ObjectType::XRecord(record)) = doc.objects.get(&handle) else {
        return Err("The reference contains an invalid parameter record.");
    };
    let owner = record.owner;
    let Some(ObjectType::Dictionary(owner)) = doc.objects.get_mut(&owner) else {
        return Err("The reference contains an invalid parameter dictionary.");
    };
    owner.entries.retain(|(_, entry)| *entry != handle);
    doc.objects.remove(&handle);
    Ok(())
}

/// The visibility state's name in the reference's saved state record.
pub fn saved_visibility_name(doc: &Document, insert: Handle, id: i32) -> Option<&str> {
    let handle = cache(doc, insert, id).ok()??;
    let Some(ObjectType::XRecord(record)) = doc.objects.get(&handle) else {
        return None;
    };
    record.entries.iter().find_map(|e| match &e.value {
        XRecordValue::String(value) if e.code == 1 => Some(value.as_str()),
        _ => None,
    })
}

/// Write a visibility state's name into the reference's saved state record,
/// the code 1 string other readers take the current state from. A reference
/// with no saved record reads as the first state, so it gets one; `point` is
/// the parameter's place in the definition.
pub fn save_visibility_name(
    doc: &mut Document,
    insert: Handle,
    id: i32,
    point: document::types::Vector3,
    name: &str,
) {
    let record = match cache(doc, insert, id) {
        Ok(Some(handle)) => Ok(handle),
        Ok(None) => ensure_record(doc, insert, id, || {
            // The two 1071 values are the same in every saved visibility record.
            vec![
                XRecordEntry::int32(1071, 135_625_452),
                XRecordEntry::int32(1071, 184_556_386),
                XRecordEntry::int16(70, 25),
                XRecordEntry::int16(70, 104),
                XRecordEntry::new(10, XRecordValue::Point3D(point.x, point.y, point.z)),
                XRecordEntry::new(1, XRecordValue::String(String::new())),
            ]
        }),
        Err(error) => Err(error),
    };
    let Ok(handle) = record else {
        return;
    };
    let Some(ObjectType::XRecord(record)) = doc.objects.get_mut(&handle) else {
        return;
    };
    if let Some(XRecordValue::String(value)) = record
        .entries
        .iter_mut()
        .find(|e| e.code == 1 && matches!(e.value, XRecordValue::String(_)))
        .map(|e| &mut e.value)
    {
        *value = name.to_string();
        record.raw_data.clear();
        record.raw_dwg_data = None;
    }
}

/// Update the cached visibility grip point on a reference, creating the record
/// with `fallback_name` when no visibility cache exists yet.
pub fn save_visibility_point(
    doc: &mut Document,
    insert: Handle,
    id: i32,
    point: document::types::Vector3,
    fallback_name: &str,
) {
    let handle = match cache(doc, insert, id) {
        Ok(Some(handle)) => handle,
        Ok(None) => {
            save_visibility_name(doc, insert, id, point, fallback_name);
            return;
        }
        Err(_) => return,
    };
    let Some(ObjectType::XRecord(record)) = doc.objects.get_mut(&handle) else {
        return;
    };
    if let Some(XRecordValue::Point3D(x, y, z)) = record
        .entries
        .iter_mut()
        .find_map(|entry| matches!(entry.value, XRecordValue::Point3D(..)).then_some(&mut entry.value))
    {
        *x = point.x;
        *y = point.y;
        *z = point.z;
    } else {
        record.entries.push(XRecordEntry::new(
            10,
            XRecordValue::Point3D(point.x, point.y, point.z),
        ));
    }
    record.raw_data.clear();
    record.raw_dwg_data = None;
}

pub fn clear_canonical_inputs(doc: &mut Document, insert: Handle) {
    crate::entities::dispatch::set_entity_xdata(doc, insert, super::flip_graph::INPUTS, None);
}

/// Evaluated definition-plane coordinates, independent of display grip locations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParameterFrame {
    pub base: DVec3,
    pub end: DVec3,
}

impl ParameterFrame {
    fn validate(mut self, p: &Parameter) -> Result<Self, &'static str> {
        // A Point parameter has its position only; the base an action took
        // along with it in its plane (a Flip reflects both ends) is not its
        // own (#5309).
        if p.point && (self.base.z - p.base.z).abs() <= 1e-8 {
            self.base = p.base;
        }
        if !self.base.is_finite()
            || !self.end.is_finite()
            || (self.base.z - p.base.z).abs() > 1e-8
            || (self.end.z - p.end.z).abs() > 1e-8
        {
            return Err(
                "The reference parameter frame must be finite and in its definition plane.",
            );
        }
        Ok(self)
    }
}

pub fn frame(
    doc: &Document,
    insert: Handle,
    p: &Parameter,
) -> Result<ParameterFrame, &'static str> {
    let cached = cached_frame(doc, insert, p)?;
    if !p.linear {
        return Ok(cached);
    }
    let Some(def) = definition(doc, insert) else {
        return Ok(cached);
    };
    let parameters = all_parameters(doc, def);
    let turn = super::carry::turn_of(doc, def, &parameters, p.handle, |rotation| {
        cached_frame(doc, insert, rotation)
    })?;
    Ok(match turn {
        Some(turn) => super::carry::shown(p, cached, turn),
        None => cached,
    })
}

fn cached_frame(
    doc: &Document,
    insert: Handle,
    p: &Parameter,
) -> Result<ParameterFrame, &'static str> {
    let Some(h) = cache(doc, insert, p.id)? else {
        return ParameterFrame {
            base: p.base,
            end: p.end,
        }
        .validate(p);
    };
    let Some(ObjectType::XRecord(r)) = doc.objects.get(&h) else {
        return Err("The reference contains an invalid parameter record.");
    };
    if !r.entries_complete {
        return Err("The reference parameter cache is incomplete.");
    }
    let points = r
        .entries
        .iter()
        .filter_map(|e| e.value.as_point3d())
        .map(|(x, y, z)| DVec3::new(x, y, z))
        .collect::<Vec<_>>();
    let missing = "The reference parameter cache has no finite endpoint.";
    let a = *points.first().ok_or(missing)?;
    let result = if p.point {
        ParameterFrame {
            base: p.base,
            end: a,
        }
    } else {
        let b = *points.get(1).ok_or(missing)?;
        // An XY cache holds the endpoints the way the definition does. Caches
        // written by earlier builds hold the Y and X corners instead; those
        // keep the base's X in the first point and its Y in the second.
        let corners = p.xy
            && a.distance(p.base) > 1e-8
            && (a.x - p.base.x).abs() <= 1e-8
            && (b.y - p.base.y).abs() <= 1e-8;
        if corners {
            ParameterFrame {
                base: DVec3::new(a.x, b.y, a.z),
                end: DVec3::new(b.x, a.y, b.z),
            }
        } else {
            ParameterFrame { base: a, end: b }
        }
    };
    let result = result.validate(p)?;
    // The angle comes from the frame alone. A reference point somewhere
    // else is kept as it was saved (#5309: a rotated, unflipped reference
    // saved it at another angle); the next edit writes the definition's.
    if p.rotation && points.get(3).is_none_or(|reference| !reference.is_finite()) {
        return Err("The rotation reference point is unavailable.");
    }
    Ok(result)
}

#[cfg(any(test, feature = "test-hooks"))]
pub fn current(
    doc: &Document,
    insert: Handle,
    p: &Parameter,
) -> Result<DVec3, &'static str> {
    let frame = frame(doc, insert, p)?;
    Ok(frame.end)
}

fn frame_value(p: &Parameter, frame: ParameterFrame) -> Value {
    if frame.base.distance(p.base) > 1e-10 {
        Value::Frame {
            base: frame.base,
            end: frame.end,
        }
    } else {
        Value::Point(frame.end)
    }
}

pub fn test_frame(
    doc: &Document,
    insert: Handle,
    p: &Parameter,
) -> Result<ParameterFrame, &'static str> {
    if cache(doc, insert, p.id)?.is_some() {
        frame(doc, insert, p)
    } else {
        ParameterFrame {
            base: p.base,
            end: super::current(doc, p),
        }
        .validate(p)
    }
}

pub fn test_value(
    doc: &Document,
    insert: Handle,
    p: &Parameter,
) -> Result<Value, &'static str> {
    if cache(doc, insert, p.id)?.is_some() {
        value(doc, insert, p)
    } else {
        super::value(doc, p)
    }
}

/// Use the reference's resolved reflection line for Flip grip presentation.
pub fn grip_parameter(
    doc: &Document,
    insert: Handle,
    p: &Parameter,
    testing: bool,
) -> Result<Parameter, &'static str> {
    let mut result = p.clone();
    if p.flip {
        let frame = if testing {
            test_frame(doc, insert, p)?
        } else {
            frame(doc, insert, p)?
        };
        let delta = frame.base - p.base;
        result.base = frame.base;
        result.end = frame.end;
        result.reference += delta;
        result.grip_location = result.grip_location.map(|position| position + delta);
    }
    Ok(result)
}

pub fn action_grips(
    doc: &Document,
    baseline: &Document,
    definition: Handle,
    insert: Handle,
    parameter: &Parameter,
    value: Value,
    testing: bool,
) -> Vec<crate::scene::block_grips::runtime::Grip> {
    if !shown_in_state(doc, baseline, definition, insert, parameter.handle) {
        return Vec::new();
    }
    let mut grips =
        crate::scene::block_grips::runtime::action_grips(baseline, definition, parameter, value);
    if let Some(plan) = super::flip_graph::Plan::new(baseline, definition) {
        if plan
            .present_grips(
                super::ReferenceSite { doc, definition, insert },
                baseline,
                parameter,
                value,
                testing,
                &mut grips,
            )
            .is_err()
        {
            return Vec::new();
        }
    }
    grips
}

/// A state governs the definition, but the displayed value belongs to the INSERT.
pub fn update_attribute_visibility(doc: &mut Document, insert: Handle, index: usize) {
    let Some((_, parameter)) = doc.dynamic_visibility_for_insert(insert) else {
        return;
    };
    let Some(state) = parameter.states.get(index) else {
        return;
    };
    let mut flags = parameter
        .all_blocks
        .iter()
        .filter_map(|h| {
            let EntityType::AttributeDefinition(def) = doc.get_entity(*h)? else {
                return None;
            };
            Some((def.tag.clone(), !state.visible_blocks.contains(h)))
        })
        .collect::<Vec<_>>();
    let (node, name) = (parameter.eval_node_id, state.name.clone());
    if let Some(EntityType::Insert(reference)) = doc.get_entity_mut(insert) {
        for attr in &mut reference.attributes {
            if let Some(i) = flags
                .iter()
                .position(|(tag, _)| tag.eq_ignore_ascii_case(&attr.tag))
            {
                attr.common.invisible = flags.remove(i).1;
            }
        }
    }
    refresh_visibility_fields(doc, insert, node, &name);
}

/// The attribute texts a reference shows, to tell afterwards whether a
/// visibility change gave one of them new text.
pub fn attribute_texts(doc: &Document, insert: Handle) -> Vec<String> {
    match doc.get_entity(insert) {
        Some(EntityType::Insert(reference)) => {
            reference.attributes.iter().map(|a| a.value.clone()).collect()
        }
        _ => Vec::new(),
    }
}

/// A Flip places text by the box of the text the reference shows. When a
/// visibility change gives an attribute a longer or shorter text while one of
/// the reference's Flips is on, the reference is built again so that text is
/// placed for its new length (#4965).
pub fn replace_flipped_texts(doc: &mut Document, insert: Handle, before: &[String]) {
    if attribute_texts(doc, insert) == before {
        return;
    }
    let Some(def) = definition(doc, insert) else {
        return;
    };
    let flipped = all_parameters(doc, def)
        .iter()
        .any(|p| p.flip && matches!(value(doc, insert, p), Ok(Value::Flip(true))));
    if flipped {
        if let Ok(rebuilt) = refresh(doc, def) {
            *doc = rebuilt;
        }
    }
}

/// Every reference whose attribute shows its visibility state through a
/// field, read again: a regeneration brings such text up to date, as it does
/// for drawings saved while it was stale.
pub fn refresh_all_visibility_fields(doc: &mut Document) -> Vec<Handle> {
    let mut changed = Vec::new();
    if !doc.fields.values().any(|f| f.code.contains(".VisibilityState")) {
        return changed;
    }
    let inserts: Vec<Handle> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Insert(i) if !i.attributes.is_empty() => Some(i.common.handle),
            _ => None,
        })
        .collect();
    for insert in inserts {
        let Some(def) = definition(doc, insert) else {
            continue;
        };
        let Some(index) = super::representation::visibility_state(doc, doc, def, insert) else {
            continue;
        };
        let Some((_, parameter)) = doc.dynamic_visibility_for_insert(insert) else {
            continue;
        };
        let Some(state) = parameter.states.get(index) else {
            continue;
        };
        let (node, name) = (parameter.eval_node_id, state.name.clone());
        changed.extend(refresh_visibility_fields(doc, insert, node, &name));
    }
    changed
}

/// An attribute whose field shows the reference's visibility state
/// (`Object(…).Parameter(<node>).VisibilityState`) reads the state the
/// reference is in now, as soon as it changes (#4965).
fn refresh_visibility_fields(
    doc: &mut Document,
    insert: Handle,
    node: i32,
    name: &str,
) -> Vec<Handle> {
    let mut changed = Vec::new();
    let before = doc.get_entity_arc(insert);
    let Some(EntityType::Insert(reference)) = before.as_deref() else {
        return changed;
    };
    let hosts: Vec<Handle> = reference.attributes.iter().map(|a| a.common.handle).collect();
    let property = format!(".Parameter({node}).VisibilityState");
    // The attribute a `_text` container belongs to: up its owner chain
    // (field, ACAD_FIELD dictionary, extension dictionary, attribute).
    let host_of = |doc: &Document, mut h: Handle| {
        for _ in 0..6 {
            h = match (doc.fields.get(&h), doc.objects.get(&h)) {
                (Some(field), _) => field.owner,
                (None, Some(ObjectType::Dictionary(d))) => d.owner,
                _ => return None,
            };
            if hosts.contains(&h) {
                return Some(h);
            }
        }
        None
    };
    let mut updates = Vec::new();
    for container in doc.fields.values().filter(|f| f.evaluator == "_text") {
        let Some(host) = host_of(doc, container.handle) else {
            continue;
        };
        let mut kids: Vec<_> = doc
            .fields
            .values()
            .filter(|f| f.owner == container.handle)
            .collect();
        kids.sort_by_key(|f| u64::from(f.handle));
        let mut text = container.code.clone();
        let mut state_fields = Vec::new();
        for (index, kid) in kids.iter().enumerate() {
            let shows_state = kid.code.contains(&property)
                && (kid.objects.contains(&insert) || kid.code.contains("?BlockRefId"));
            let shown = if shows_state {
                state_fields.push(kid.handle);
                name.to_string()
            } else {
                match doc.objects.get(&kid.handle) {
                    Some(ObjectType::Field(f)) if !f.value.display().is_empty() => {
                        f.value.display().to_string()
                    }
                    Some(ObjectType::Field(f)) => f.value_string.clone(),
                    _ => String::new(),
                }
            };
            text = text.replace(&format!("%<\\_FldIdx {index}>%"), &shown);
        }
        if !state_fields.is_empty() {
            updates.push((host, text, state_fields));
        }
    }
    for (host, text, state_fields) in updates {
        for field in state_fields {
            if let Some(ObjectType::Field(f)) = doc.objects.get_mut(&field) {
                f.value.text = name.to_string();
                f.value.formatted_value = name.to_string();
                f.value_string = name.to_string();
                f.value_string_length = name.encode_utf16().count() as i32;
            }
        }
        if let Some(EntityType::Insert(reference)) = doc.get_entity_mut(insert) {
            if let Some(attribute) = reference
                .attributes
                .iter_mut()
                .find(|a| a.common.handle == host)
            {
                if attribute.value != text {
                    changed.push(host);
                }
                attribute.value = text.clone();
            }
        }
        if let Some(EntityType::AttributeEntity(stored)) = doc.get_entity_mut(host) {
            stored.value = text;
        }
    }
    if !changed.is_empty() {
        crate::entities::text_start::follow_edits(doc, [(insert, before.as_deref())]);
    }
    changed
}

/// Whether the reference's visibility state shows a parameter. States saved
/// by other CAD programs list the parameters they show; a definition whose
/// states list none (as this program's authoring leaves them) shows all.
pub fn shown_in_state(
    doc: &Document,
    baseline: &Document,
    definition: Handle,
    insert: Handle,
    parameter: Handle,
) -> bool {
    let Some(states) = crate::scene::block_visibility::parameter(baseline, definition) else {
        return true;
    };
    if states
        .states
        .iter()
        .all(|state| state.visible_params.is_empty())
    {
        return true;
    }
    super::representation::visibility_state(baseline, doc, definition, insert)
        .and_then(|index| states.states.get(index))
        .is_none_or(|state| state.visible_params.contains(&parameter))
}

pub fn value(doc: &Document, insert: Handle, p: &Parameter) -> Result<Value, &'static str> {
    if !p.flip {
        let frame = frame(doc, insert, p)?;
        return Ok(frame_value(p, frame));
    }
    let Some(h) = cache(doc, insert, p.id)? else {
        return Ok(Value::Flip(false));
    };
    let Some(ObjectType::XRecord(r)) = doc.objects.get(&h) else {
        return Err("Invalid Flip parameter record.");
    };
    if !r.entries_complete {
        return Err("The Flip parameter cache is incomplete.");
    }
    let points = r
        .entries
        .iter()
        .filter_map(|e| e.value.as_point3d())
        .map(|(x, y, z)| DVec3::new(x, y, z))
        .collect::<Vec<_>>();
    if points.len() < 2
        || !points[0].is_finite()
        || !points[1].is_finite()
        || (points[0].z - p.base.z).abs() > 1e-8
        || (points[1].z - p.end.z).abs() > 1e-8
    {
        return Err("This reference uses an unsupported Flip reflection line.");
    }
    let state = r.entries.iter().skip(4).rev().find_map(|e| match e.value {
        XRecordValue::Int16(s) => Some(s),
        _ => None,
    });
    match state {
        Some(0) => Ok(Value::Flip(false)),
        Some(1) => Ok(Value::Flip(true)),
        _ => Ok(Value::Flip(false)),
    }
}

pub fn ensure_dictionary(
    doc: &mut Document,
    owner: Handle,
    key: &str,
) -> Result<Handle, &'static str> {
    if let Some(h) = entry(doc, owner, key)? {
        if matches!(doc.objects.get(&h), Some(ObjectType::Dictionary(_)))
            && doc.object_owner(h) == Some(owner)
        {
            return Ok(h);
        }
        return Err("The reference contains an invalid parameter dictionary.");
    }
    let h = doc.allocate_handle();
    let mut d = Dictionary::new();
    d.handle = h;
    d.owner = owner;
    d.reactors.push(owner);
    doc.objects.insert(h, ObjectType::Dictionary(d));
    if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&owner) {
        d.add_entry(key, h);
    }
    Ok(h)
}

pub fn save(
    doc: &mut Document,
    insert: Handle,
    p: &Parameter,
    value: Value,
) -> Result<(), &'static str> {
    if let Value::Frame { base, end } = value {
        return save_frame(doc, insert, p, ParameterFrame { base, end });
    }
    if let Value::Point(end) = value {
        if p.flip {
            return Err("Use the Flip state for this parameter.");
        }
        let mut frame = frame(doc, insert, p)?;
        frame.end = end;
        return save_frame(doc, insert, p, frame);
    }
    if !p.flip {
        return Err("Select a Flip parameter.");
    }
    let Value::Flip(state) = value else {
        unreachable!()
    };
    let mut staged = doc.clone();
    let h = ensure_cache(&mut staged, insert, p)?;
    let Some(ObjectType::XRecord(r)) = staged.objects.get_mut(&h) else {
        return Err("Invalid parameter record.");
    };
    if !r.entries_complete {
        return Err("The reference parameter cache is incomplete.");
    }
    let entry = r
        .entries
        .iter_mut()
        .skip(4)
        .rev()
        .find(|e| matches!(e.value, XRecordValue::Int16(_)))
        .ok_or("The Flip cache has no state.")?;
    entry.value = XRecordValue::Int16(i16::from(state));
    r.raw_data.clear();
    r.raw_dwg_data = None;
    *doc = staged;
    Ok(())
}

/// Persist both endpoints without changing the parameter or any display grip.
pub fn save_frame(
    doc: &mut Document,
    insert: Handle,
    p: &Parameter,
    frame: ParameterFrame,
) -> Result<(), &'static str> {
    let frame = frame.validate(p)?;
    // Validate existing metadata before allocating or modifying owned records.
    self::frame(doc, insert, p)?;
    let mut staged = doc.clone();
    let h = ensure_cache(&mut staged, insert, p)?;
    let Some(ObjectType::XRecord(r)) = staged.objects.get_mut(&h) else {
        return Err("Invalid parameter record.");
    };
    let mut points = r
        .entries
        .iter_mut()
        .filter(|e| matches!(e.value, XRecordValue::Point3D(..)));
    let mut put = |point: DVec3| -> Result<(), &'static str> {
        let entry = points
            .next()
            .ok_or("The reference parameter cache has no endpoint.")?;
        entry.value = XRecordValue::Point3D(point.x, point.y, point.z);
        Ok(())
    };
    if p.point {
        put(frame.end)?;
    } else {
        put(frame.base)?;
        put(frame.end)?;
    }
    if p.rotation {
        write_rotation_reference(r, p.reference + frame.base - p.base)?;
    }
    r.raw_data.clear();
    r.raw_dwg_data = None;
    *doc = staged;
    Ok(())
}

pub fn action_base(
    doc: &Document,
    insert: Handle,
    node_id: i32,
) -> Result<Option<DVec3>, &'static str> {
    let Some(h) = cache(doc, insert, node_id)? else {
        return Ok(None);
    };
    let Some(ObjectType::XRecord(record)) = doc.objects.get(&h) else {
        return Err("The reference action cache is unavailable.");
    };
    for entry in &record.entries {
        if let Some((x, y, z)) = entry.value.as_point3d() {
            let pt = DVec3::new(x, y, z);
            if pt.is_finite() {
                return Ok(Some(pt));
            }
        }
    }
    Ok(None)
}

/// Native `(1071, 1071)` class signature tags stored at the head of
/// `AppDataCache/ACAD_ENHANCEDBLOCKDATA/<node_id>` XRecords.
fn object_class_tags(doc: &Document, handle: Handle) -> (i32, i32) {
    match doc.objects.get(&handle) {
        Some(ObjectType::BlockVisibilityParameter(_)) => (135_625_452, 184_556_386),
        Some(ObjectType::DynamicBlock(object)) => match &object.data {
            DynamicBlockData::LinearParameter(_) => (18_597_260, 25_303_744),
            DynamicBlockData::FlipParameter(_) => (6_887_019, 9_372_877),
            DynamicBlockData::ScaleAction(_) => (2_551_693, 3_435_815),
            DynamicBlockData::AlignmentParameter(_) => (82_446_124, 112_284_408),
            DynamicBlockData::BasePointParameter(_) => (82_437_801, 112_294_725),
            DynamicBlockData::VerticalConstraintParameter(_) => (758_938_381, 1_206_874_891),
            DynamicBlockData::HorizontalConstraintParameter(_) => (105_960_582, 676_247_459),
            _ => (0, 0),
        },
        _ => (0, 0),
    }
}

fn object_eval_node_id(doc: &Document, handle: Handle) -> Option<i32> {
    match doc.objects.get(&handle)? {
        ObjectType::BlockVisibilityParameter(p) => Some(p.eval_node_id),
        ObjectType::DynamicBlock(object) => match &object.data {
            DynamicBlockData::LinearParameter(p) => Some(p.parameter.parameter.element.eval.node_id),
            DynamicBlockData::FlipParameter(p) => Some(p.parameter.parameter.element.eval.node_id),
            DynamicBlockData::ScaleAction(a) => Some(a.action.action.element.eval.node_id),
            DynamicBlockData::AlignmentParameter(p) => Some(p.parameter.parameter.element.eval.node_id),
            DynamicBlockData::BasePointParameter(p) => Some(p.parameter.parameter.element.eval.node_id),
            DynamicBlockData::VerticalConstraintParameter(p) => {
                Some(p.constraint.parameter.parameter.element.eval.node_id)
            }
            DynamicBlockData::HorizontalConstraintParameter(p) => {
                Some(p.constraint.parameter.parameter.element.eval.node_id)
            }
            _ => None,
        },
        _ => None,
    }
}

fn node_class_tags(doc: &Document, insert: Handle, node_id: i32) -> (i32, i32) {
    let Some(def) = definition(doc, insert) else {
        return (0, 0);
    };
    let Ok(Some(graph)) = authoring::graph(doc, def) else {
        return (0, 0);
    };
    let Some(ObjectType::DynamicBlock(object)) = doc.objects.get(&graph) else {
        return (0, 0);
    };
    let DynamicBlockData::EvaluationGraph(graph) = &object.data else {
        return (0, 0);
    };
    graph
        .nodes
        .iter()
        .find(|node| object_eval_node_id(doc, node.expression) == Some(node_id))
        .map(|node| object_class_tags(doc, node.expression))
        .unwrap_or((0, 0))
}

pub fn save_action_base(
    doc: &mut Document,
    insert: Handle,
    node_id: i32,
    base: DVec3,
) -> Result<(), &'static str> {
    if !base.is_finite() {
        return Err("The action base point must be finite.");
    }
    let (tag_a, tag_b) = node_class_tags(doc, insert, node_id);
    let mut owner = doc.ensure_extension_dictionary(insert);
    for key in [
        "AcDbBlockRepresentation",
        "AppDataCache",
        "ACAD_ENHANCEDBLOCKDATA",
    ] {
        owner = ensure_dictionary(doc, owner, key)?;
    }
    let key = node_id.to_string();
    if let Some(h) = entry(doc, owner, &key)? {
        let Some(ObjectType::XRecord(record)) = doc.objects.get_mut(&h) else {
            return Err("The reference action cache is unavailable.");
        };
        if let Some(entry) = record
            .entries
            .iter_mut()
            .find(|e| matches!(e.value, XRecordValue::Point3D(..)))
        {
            entry.value = XRecordValue::Point3D(base.x, base.y, base.z);
        } else {
            record.entries.push(XRecordEntry::new(
                10,
                XRecordValue::Point3D(base.x, base.y, base.z),
            ));
        }
        record.raw_data.clear();
        record.raw_dwg_data = None;
    } else {
        let h = doc.allocate_handle();
        let mut r = XRecord::named(&key);
        r.handle = h;
        r.owner = owner;
        r.reactors.push(owner);
        r.cloning_flags = document::objects::DictionaryCloningFlags::KeepExisting;
        r.entries = vec![
            XRecordEntry::int32(1071, tag_a),
            XRecordEntry::int32(1071, tag_b),
            XRecordEntry::int16(70, 25),
            XRecordEntry::int16(70, 104),
            XRecordEntry::new(10, XRecordValue::Point3D(base.x, base.y, base.z)),
        ];
        doc.objects.insert(h, ObjectType::XRecord(r));
        if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&owner) {
            d.add_entry(&key, h);
        }
    }
    Ok(())
}

pub fn load_action_bases(
    doc: &Document,
    insert: Handle,
    definition: Handle,
) -> Result<std::collections::BTreeMap<Handle, DVec3>, &'static str> {
    let mut bases = std::collections::BTreeMap::new();
    for (handle, _, kind, _) in super::actions(doc, definition) {
        if kind != Kind::Scale {
            continue;
        }
        if !super::options::base(doc, handle).is_some_and(|a| a.dependent) {
            continue;
        }
        let Some(node_id) = super::action_node_id(doc, handle) else {
            continue;
        };
        if let Some(base) = action_base(doc, insert, node_id)? {
            bases.insert(handle, base);
        }
    }
    Ok(bases)
}

pub fn save_action_bases(
    doc: &mut Document,
    insert: Handle,
    _definition: Handle,
    bases: &std::collections::BTreeMap<Handle, DVec3>,
) -> Result<(), &'static str> {
    for (&handle, &base) in bases {
        let Some(node_id) = super::action_node_id(doc, handle) else {
            continue;
        };
        save_action_base(doc, insert, node_id, base)?;
    }
    Ok(())
}

/// Preserve accumulated displacement while an authored pivot moves; caches
/// belonging to a new association or an independent action cannot be reused.
fn migrate_action_bases(
    doc: &mut Document,
    before: &Document,
    insert: Handle,
    definition: Handle,
) -> Result<(), &'static str> {
    let parameters = all_parameters(doc, definition);
    let previous_parameters = all_parameters(before, definition);
    let actions: Vec<_> = super::actions(doc, definition)
        .into_iter()
        .filter(|(_, _, kind, _)| *kind == Kind::Scale)
        .map(|(handle, _, _, code)| (handle, code))
        .collect();
    for (handle, code) in actions {
        let Some(id) = super::action_node_id(doc, handle) else {
            continue;
        };
        let current = super::options::base(doc, handle).cloned();
        let previous = super::options::base(before, handle);
        let old_code = super::actions(before, definition)
            .into_iter()
            .find(|(h, _, kind, _)| *h == handle && *kind == Kind::Scale)
            .map(|(_, _, _, code)| code);
        let parameter = parameters.iter().find(|p| p.id == code);
        let old_parameter = previous_parameters.iter().find(|p| Some(p.id) == old_code);
        match (current, previous, parameter, old_parameter) {
            (Some(current), Some(previous), Some(p), Some(old))
                if current.dependent && previous.dependent && p.handle == old.handle =>
            {
                if let Some(base) = action_base(doc, insert, id)? {
                    let delta = super::options::pivot(&current, p.base)?
                        - super::options::pivot(previous, old.base)?;
                    if delta.length_squared() > 0. {
                        save_action_base(doc, insert, id, base + delta)?;
                    }
                }
            }
            _ => remove_cache(doc, insert, id)?,
        }
    }
    Ok(())
}

/// Reset discards per-reference dependent pivots along with parameter frames.
fn clear_action_bases(
    doc: &mut Document,
    insert: Handle,
    definition: Handle,
) -> Result<(), &'static str> {
    let ids: Vec<_> = super::actions(doc, definition)
        .into_iter()
        .filter(|(handle, _, kind, _)| {
            *kind == Kind::Scale && super::options::base(doc, *handle).is_some_and(|a| a.dependent)
        })
        .filter_map(|(handle, _, _, _)| super::action_node_id(doc, handle))
        .collect();
    for id in ids {
        remove_cache(doc, insert, id)?;
    }
    Ok(())
}

pub fn update_action_bases(
    doc: &Document,
    insert: Handle,
    definition: Handle,
    parameters: &[Parameter],
    previous_frames: &std::collections::BTreeMap<Handle, ParameterFrame>,
    current_frames: &std::collections::BTreeMap<Handle, ParameterFrame>,
    parameter_edited: Handle,
) -> Result<std::collections::BTreeMap<Handle, DVec3>, &'static str> {
    let mut bases = load_action_bases(doc, insert, definition)?;
    let actions = super::actions(doc, definition);
    for &(handle, _, kind, code) in &actions {
        if kind != Kind::Scale {
            continue;
        }
        let Some(action_with_base) = super::options::base(doc, handle) else {
            continue;
        };
        if !action_with_base.dependent {
            continue;
        }
        let Some(p) = parameters.iter().find(|p| p.id == code) else {
            continue;
        };
        let prev_frame = previous_frames
            .get(&p.handle)
            .copied()
            .unwrap_or(ParameterFrame {
                base: p.base,
                end: p.end,
            });
        let pivot_def = super::options::pivot(action_with_base, p.base)?;
        let prev_act_base = bases
            .get(&handle)
            .copied()
            .unwrap_or(prev_frame.base + (pivot_def - p.base));

        if p.handle == parameter_edited {
            let mut new_frame = current_frames.get(&p.handle).copied().unwrap_or(prev_frame);
            let mut p_with_base = p.clone();
            p_with_base.end += new_frame.base - p_with_base.base;
            p_with_base.base = new_frame.base;
            if let Ok(constrained) =
                super::constrain_parameter_position(doc, &p_with_base, new_frame.end)
            {
                new_frame.end = constrained;
            }
            let prev_dist = prev_frame.end.distance(prev_frame.base);
            let new_dist = new_frame.end.distance(new_frame.base);
            let def_dist = p.end.distance(p.base);
            if new_frame.base.distance(p.base) < 1e-9 && (new_dist - def_dist).abs() < 1e-9 {
                bases.insert(handle, pivot_def);
            } else if prev_dist > 1e-9 && new_dist > 1e-9 {
                let pivot = new_frame.base + (pivot_def - p.base);
                let delta = prev_act_base - pivot;
                let new_act_base = pivot + delta * (new_dist / prev_dist);
                bases.insert(handle, new_act_base);
            } else {
                bases.insert(handle, prev_act_base);
            }
        } else {
            bases.insert(handle, prev_act_base);
        }
    }
    Ok(bases)
}

fn write_rotation_reference(record: &mut XRecord, point: DVec3) -> Result<(), &'static str> {
    let entry = record
        .entries
        .iter_mut()
        .filter(|entry| matches!(entry.value, XRecordValue::Point3D(..)))
        .nth(3)
        .ok_or("The rotation parameter cache has no reference point.")?;
    entry.value = XRecordValue::Point3D(point.x, point.y, point.z);
    Ok(())
}

pub(super) fn migrate_rotation_reference(
    doc: &mut Document,
    insert: Handle,
    old: &Parameter,
    new: &Parameter,
) -> Result<(), &'static str> {
    let Some(handle) = cache(doc, insert, old.id)? else {
        return Ok(());
    };
    // A live edit may already have updated the cache when BSAVE sees it again.
    let stored = frame(doc, insert, old).or_else(|_| frame(doc, insert, new))?;
    let Some(ObjectType::XRecord(record)) = doc.objects.get_mut(&handle) else {
        return Err("The reference contains an invalid parameter record.");
    };
    write_rotation_reference(record, new.reference + stored.base - new.base)?;
    record.raw_data.clear();
    record.raw_dwg_data = None;
    Ok(())
}

/// The saved record of parameter `id`, made from `entries` when there is none.
fn ensure_record(
    doc: &mut Document,
    insert: Handle,
    id: i32,
    entries: impl FnOnce() -> Vec<XRecordEntry>,
) -> Result<Handle, &'static str> {
    if !matches!(doc.get_entity(insert), Some(EntityType::Insert(_))) {
        return Err("Select a block reference.");
    }
    let mut owner = doc.ensure_extension_dictionary(insert);
    if doc.object_owner(owner) != Some(insert) {
        return Err("The reference parameter dictionary has an invalid owner.");
    }
    for key in [
        "AcDbBlockRepresentation",
        "AppDataCache",
        "ACAD_ENHANCEDBLOCKDATA",
    ] {
        owner = ensure_dictionary(doc, owner, key)?;
    }
    let key = id.to_string();
    let h = if let Some(h) = entry(doc, owner, &key)? {
        if doc.object_owner(h) != Some(owner) {
            return Err("The reference parameter record has an invalid owner.");
        }
        h
    } else {
        let h = doc.allocate_handle();
        let mut r = XRecord::named(&key);
        r.handle = h;
        r.owner = owner;
        r.reactors.push(owner);
        r.cloning_flags = document::objects::DictionaryCloningFlags::KeepExisting;
        r.entries = entries();
        doc.objects.insert(h, ObjectType::XRecord(r));
        if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&owner) {
            d.add_entry(&key, h);
        }
        h
    };
    Ok(h)
}

fn ensure_cache(doc: &mut Document, insert: Handle, p: &Parameter) -> Result<Handle, &'static str> {
    let (tag_a, tag_b) = object_class_tags(doc, p.handle);
    ensure_record(doc, insert, p.id, || {
        let mut entries = vec![
            XRecordEntry::int32(1071, tag_a),
            XRecordEntry::int32(1071, tag_b),
            XRecordEntry::int16(70, 25),
            XRecordEntry::int16(70, 104),
        ];
        let points = if p.point {
            vec![p.end]
        } else if p.xy {
            vec![
                DVec3::new(p.base.x, p.end.y, p.base.z),
                DVec3::new(p.end.x, p.base.y, p.end.z),
                -DVec3::Z,
            ]
        } else if p.rotation {
            vec![p.base, p.end, -DVec3::Z, p.reference]
        } else if !p.linear && !p.flip {
            vec![p.base, p.end, -DVec3::Z, p.end]
        } else {
            vec![p.base, p.end, -DVec3::Z]
        };
        for v in points {
            entries.push(XRecordEntry::new(10, XRecordValue::Point3D(v.x, v.y, v.z)));
        }
        if p.flip {
            entries.push(XRecordEntry::int16(70, 0));
        }
        entries
    })
}

pub fn definition(doc: &Document, insert: Handle) -> Option<Handle> {
    let EntityType::Insert(i) = doc.get_entity(insert)? else {
        return None;
    };
    let s = i.x_scale().abs();
    if s < 1e-12
        || (i.y_scale().abs() - s).abs() > 1e-10 * s.max(1.)
        || (i.z_scale().abs() - s).abs() > 1e-10 * s.max(1.)
    {
        return None;
    }
    doc.dynamic_definition_for_insert(insert)
}

/// Build a minimal document containing only `insert`, `def`, the insert's
/// current representation block, and any nested blocks they reference.
/// Avoids cloning unrelated ModelSpace/PaperSpace entities during live previews.
pub fn scoped_document_for_insert(doc: &Document, insert: Handle, def: Handle) -> Document {
    let mut handles_to_copy = vec![insert];
    let mut visited_blocks = rustc_hash::FxHashSet::default();
    let mut block_queue: Vec<String> = Vec::new();
    if let Some(def_record) = doc.block_records.iter().find(|b| b.handle == def) {
        block_queue.push(def_record.name.clone());
    }
    if let Some(EntityType::Insert(reference)) = doc.get_entity(insert) {
        block_queue.push(reference.block_name.clone());
    }
    while let Some(name) = block_queue.pop() {
        let Some(record) = doc.block_records.get(&name) else {
            continue;
        };
        if !visited_blocks.insert(record.handle) {
            continue;
        }
        for h in record
            .entity_handles
            .iter()
            .copied()
            .chain([record.block_entity_handle, record.block_end_handle])
            .filter(|handle| !handle.is_null())
        {
            handles_to_copy.push(h);
            if let Some(EntityType::Insert(nested)) = doc.get_entity(h) {
                block_queue.push(nested.block_name.clone());
            }
        }
    }
    let insert_owner = doc.get_entity(insert).map(|e| e.common().owner_handle);
    let mut copied_handles: rustc_hash::FxHashSet<_> = handles_to_copy.iter().copied().collect();
    for handle in &handles_to_copy {
        if let Some(EntityType::Insert(reference)) = doc.get_entity(*handle) {
            copied_handles.extend(reference.attributes.iter().map(|a| a.common.handle));
        }
    }
    let omitted_blocks: rustc_hash::FxHashSet<_> = doc
        .block_records
        .iter()
        .filter(|record| {
            !visited_blocks.contains(&record.handle)
                && Some(record.handle) != insert_owner
                && record.layout.is_null()
                && !record.name.eq_ignore_ascii_case("*Model_Space")
                && !record.name.to_ascii_uppercase().starts_with("*PAPER_SPACE")
        })
        .map(|record| record.handle)
        .collect();

    // Keep drawing-wide resources and the object trees owned by the retained
    // entities and blocks. The evaluator stages several copies of this
    // document, so each unrelated reference's parameter and dictionary
    // records would otherwise be deep-cloned on every preview.
    let mut children = rustc_hash::FxHashMap::<Handle, Vec<Handle>>::default();
    let mut pending = Vec::new();
    for &handle in doc.objects.keys() {
        if let Some(owner) = doc.object_owner(handle) {
            if omitted_blocks.contains(&owner)
                || (!copied_handles.contains(&owner) && doc.get_entity(owner).is_some())
            {
                pending.push(handle);
            } else if doc.objects.contains_key(&owner) {
                children.entry(owner).or_default().push(handle);
            }
        }
    }
    let mut omitted = rustc_hash::FxHashSet::default();
    while let Some(handle) = pending.pop() {
        if omitted.insert(handle) {
            if let Some(owned) = children.remove(&handle) {
                pending.extend(owned);
            }
        }
    }
    // The preview never writes DWG/DXF. Start with a fresh document so the
    // staged copies do not retain raw round-trip records for the whole file.
    let mut scoped = Document::with_version(doc.version);
    scoped.header = doc.header.clone();
    scoped.header.handle_seed = scoped.header.handle_seed.max(doc.next_handle());
    scoped.layers = doc.layers.clone();
    scoped.line_types = doc.line_types.clone();
    scoped.text_styles = doc.text_styles.clone();
    scoped.block_records = document::tables::Table::with_handle(doc.block_records.handle());
    for source in doc.block_records.iter().filter(|r| !omitted_blocks.contains(&r.handle)) {
        let mut record = source.clone();
        if !visited_blocks.contains(&record.handle) {
            record.entity_handles.clear();
            if Some(record.handle) == insert_owner {
                record.entity_handles.push(insert);
            }
        }
        scoped.block_records.add_or_replace(record);
    }
    scoped.dim_styles = doc.dim_styles.clone();
    scoped.app_ids = doc.app_ids.clone();
    scoped.objects = doc
        .objects
        .iter()
        .filter(|(handle, _)| !omitted.contains(handle))
        .map(|(handle, object)| (*handle, object.clone()))
        .collect();
    scoped.block_visibility_params = doc.block_visibility_params.clone();
    scoped.block_representations = doc.block_representations.clone();
    scoped.context_scales = doc.context_scales.clone();
    scoped.fields = doc.fields.clone();
    scoped.summary_info = doc.summary_info.clone();
    scoped.source_path = doc.source_path.clone();
    scoped.dgn_ls_definitions = doc.dgn_ls_definitions.clone();
    scoped.dgn_ls_components = doc.dgn_ls_components.clone();
    scoped.object_xdata = doc.object_xdata.clone();
    scoped.section_view_style = doc.section_view_style.clone();
    scoped.view_rep_refs = doc.view_rep_refs.clone();
    scoped.section_view_reps = doc.section_view_reps.clone();

    for h in handles_to_copy {
        if let Some(arc) = doc.get_entity_arc(h) {
            scoped.restore_entity_arc(arc);
        }
    }
    scoped
}

/// Local affine actions only read and modify the selected block and reference
/// state. Validate their graph against the full baseline and keep the final
/// representation in the full drawing, but limit the intermediate draft.
pub(super) fn reference_evaluation_draft(doc: &Document, insert: Handle, def: Handle) -> Document {
    // Small drafts, including those already scoped by the preview, are
    // cheaper to clone than to walk for their dependencies again.
    if doc.objects.len() >= 1024
        && super::actions(doc, def).iter().all(|(_, _, kind, _)| {
            matches!(kind, Kind::Move | Kind::Stretch | Kind::Flip | Kind::Scale)
        })
    {
        scoped_document_for_insert(doc, insert, def)
    } else {
        doc.clone()
    }
}

/// Stage and validate completely before exposing any changes to the drawing.
#[cfg(any(test, feature = "test-hooks"))]
pub fn evaluate(
    doc: &Document,
    insert: Handle,
    parameter: Handle,
    local: DVec3,
) -> Result<Option<Document>, &'static str> {
    evaluate_value(doc, insert, parameter, Value::Point(local))
}

pub fn evaluate_value(
    doc: &Document,
    insert: Handle,
    parameter: Handle,
    input: Value,
) -> Result<Option<Document>, &'static str> {
    if let Value::Frame { base, end } = input {
        return evaluate_frame(doc, insert, parameter, ParameterFrame { base, end });
    }
    if let Value::Point(mut end) = input {
        let def =
            definition(doc, insert).ok_or("Select a uniformly scaled dynamic block reference.")?;
        let p = all_parameters(doc, def)
            .into_iter()
            .find(|p| p.handle == parameter)
            .ok_or("The reference parameter is unavailable.")?;
        if !end.is_finite() {
            return Err("Specify a finite parameter position.");
        }
        end.z = p.end.z;
        let previous = frame(doc, insert, &p)?;
        return evaluate_frame(doc, insert, parameter, ParameterFrame { end, ..previous });
    }
    evaluate_input(doc, insert, parameter, input, None)
}

pub fn evaluate_frame(
    doc: &Document,
    insert: Handle,
    parameter: Handle,
    requested: ParameterFrame,
) -> Result<Option<Document>, &'static str> {
    let requested = midpoint_frame(doc, insert, parameter, requested)?;
    evaluate_input(
        doc,
        insert,
        parameter,
        Value::Point(requested.end),
        Some(requested),
    )
}

/// A linear parameter whose base location is Midpoint keeps its midpoint:
/// moving one end moves the other end by the same amount the opposite way,
/// and the value set constrains the whole distance.
fn midpoint_frame(
    doc: &Document,
    insert: Handle,
    parameter: Handle,
    requested: ParameterFrame,
) -> Result<ParameterFrame, &'static str> {
    let Some(ObjectType::DynamicBlock(object)) = doc.objects.get(&parameter) else {
        return Ok(requested);
    };
    let DynamicBlockData::LinearParameter(linear) = &object.data else {
        return Ok(requested);
    };
    if linear.parameter.parameter_base_location != 1 {
        return Ok(requested);
    }
    let Some(p) = definition(doc, insert)
        .and_then(|def| all_parameters(doc, def).into_iter().find(|p| p.handle == parameter))
    else {
        return Ok(requested);
    };
    let previous = frame(doc, insert, &p)?;
    let base_moved = requested.base.distance(previous.base) > 1e-10;
    let end_moved = requested.end.distance(previous.end) > 1e-10;
    if base_moved == end_moved {
        return Ok(requested);
    }
    let mid = (previous.base + previous.end) * 0.5;
    let axis = (previous.end - previous.base).normalize();
    // Half of the requested distance, measured from the fixed midpoint.
    let half = if end_moved {
        (requested.end - mid).dot(axis)
    } else {
        (mid - requested.base).dot(axis)
    };
    if half.is_nan() || half <= 1e-9 {
        return Err("Specify a positive parameter length.");
    }
    let base = mid - axis * half;
    let mut shifted = p.clone();
    shifted.end += base - p.base;
    shifted.base = base;
    let end = super::constrain_parameter_position(doc, &shifted, mid + axis * half)?;
    let half = (end - base).dot(axis) * 0.5;
    Ok(ParameterFrame {
        base: mid - axis * half,
        end: mid + axis * half,
    })
}

/// Where a reference's representation lies against its definition. A
/// representation AutoCAD saved after a Stretch carried the base point keeps
/// that point at its origin: the geometry and the parameter frames it stores
/// are shifted back by the base point's move. Measured on a member no action
/// edits (zero for a representation in the definition's own coordinates,
/// which is how evaluation writes them).
pub fn representation_offset(doc: &Document, insert: Handle, def: Handle) -> DVec3 {
    let Some(EntityType::Insert(reference)) = doc.get_entity(insert) else {
        return DVec3::ZERO;
    };
    let Some(representation) = doc
        .block_records
        .get(&reference.block_name)
        .filter(|record| record.handle != def)
    else {
        return DVec3::ZERO;
    };
    let edited = super::actions(doc, def)
        .iter()
        .flat_map(|(_, action, _, _)| action.dependencies.iter().copied())
        .collect::<std::collections::BTreeSet<_>>();
    // Only a base point an action carries moves the representation.
    if !crate::scene::block_basepoint::parameter(doc, def)
        .is_some_and(|(handle, _)| edited.contains(&handle))
    {
        return DVec3::ZERO;
    }
    let copies = authoring::members(doc, representation.handle)
        .into_iter()
        .filter_map(|handle| Some((authoring::element_id(doc.get_entity(handle)?)?, handle)))
        .collect::<std::collections::BTreeMap<_, _>>();
    for member in authoring::members(doc, def) {
        if edited.contains(&member) {
            continue;
        }
        let Some(original) = doc.get_entity(member) else {
            continue;
        };
        let Some(copy) = authoring::element_id(original)
            .and_then(|id| copies.get(&id))
            .and_then(|handle| doc.get_entity(*handle))
        else {
            continue;
        };
        let (Ok(from), Ok(to)) = (
            super::stretch::control_points(original),
            super::stretch::control_points(copy),
        ) else {
            continue;
        };
        let Some(shift) = from.first().zip(to.first()).map(|(a, b)| *a - *b) else {
            continue;
        };
        let tolerance = 1e-9 * (1.0 + shift.length());
        if from.len() == to.len()
            && from
                .iter()
                .zip(&to)
                .all(|(a, b)| (*a - *b - shift).length() <= tolerance)
        {
            return shift;
        }
    }
    DVec3::ZERO
}

pub fn load_frames(
    doc: &Document,
    evaluated: &mut Document,
    insert: Handle,
    parameters: &[Parameter],
) -> Result<std::collections::BTreeMap<Handle, ParameterFrame>, &'static str> {
    let shift = parameters
        .first()
        .and_then(|_| definition(doc, insert))
        .map_or(DVec3::ZERO, |def| representation_offset(doc, insert, def));
    let mut frames = std::collections::BTreeMap::new();
    for p in parameters {
        let (frame, value) = if p.flip {
            let f = frame(doc, insert, p).unwrap_or(ParameterFrame {
                base: p.base,
                end: p.end,
            });
            let v = value(doc, insert, p).unwrap_or(Value::Flip(false));
            (f, v)
        } else {
            let frame = match frame(doc, insert, p) {
                Ok(frame) => ParameterFrame {
                    base: frame.base + shift,
                    end: frame.end + shift,
                },
                Err(_) => ParameterFrame {
                    base: p.base,
                    end: p.end,
                },
            };
            (frame, Value::Point(frame.end))
        };
        frames.insert(p.handle, frame);
        super::set_value(evaluated, p, value)?;
    }
    Ok(frames)
}

pub(super) fn canonical_flip_input(
    plan: &super::flip_frames::Plan,
    site: super::ReferenceSite<'_>,
    staged: &mut Document,
    parameters: &[Parameter],
    frames: &mut std::collections::BTreeMap<Handle, ParameterFrame>,
    (parameter, input): (Handle, Value),
    testing: bool,
) -> Result<Value, &'static str> {
    let super::ReferenceSite { doc, definition, insert } = site;
    let axis = parameters
        .iter()
        .find(|p| p.handle == plan.axis())
        .ok_or("The block parameter frame is unavailable.")?;
    let old = if testing {
        test_value(doc, insert, axis)?
    } else {
        value(doc, insert, axis)?
    };
    let axis_frame = if testing {
        test_frame(doc, insert, axis)?
    } else {
        frame(doc, insert, axis)?
    };
    frames.insert(axis.handle, axis_frame);
    for handle in plan.targets() {
        let p = parameters
            .iter()
            .find(|p| p.handle == handle)
            .ok_or("The block parameter frame is unavailable.")?;
        if cache(doc, insert, p.id)?.is_none() {
            if old == Value::Flip(true) {
                return Err("The block parameter frame is unavailable.");
            }
        } else {
            let actual = if testing {
                test_frame(doc, insert, p)?
            } else {
                frame(doc, insert, p)?
            };
            frames.insert(handle, actual);
            super::set_value(staged, p, Value::Point(actual.end))?;
        }
    }
    if old != Value::Flip(true) {
        return Ok(input);
    }
    let graph = super::chains::Graph::new(staged, definition)?;
    let values = frames.iter().map(|(h, frame)| (*h, frame.end)).collect();
    let bases = frames.iter().map(|(h, frame)| (*h, frame.base)).collect();
    let autonomous = graph.autonomous(staged, Some(&values), Some(&bases))?;
    let active_axis = graph.active_frame(axis.handle, axis_frame, &autonomous);
    let input = plan.reflect_input(parameter, input, active_axis)?;
    plan.reflect_frames(frames, active_axis)?;
    for handle in plan.targets() {
        let p = parameters
            .iter()
            .find(|p| p.handle == handle)
            .ok_or("The block parameter frame is unavailable.")?;
        super::set_value(staged, p, Value::Point(frames[&handle].end))?;
    }
    Ok(input)
}

fn publish_flip_frames(
    plan: &super::flip_frames::Plan,
    staged: &Document,
    parameters: &[Parameter],
    selected: &Parameter,
    frames: &std::collections::BTreeMap<Handle, ParameterFrame>,
    resolved: &mut std::collections::BTreeMap<Handle, ParameterFrame>,
    active: &std::collections::BTreeMap<Handle, ParameterFrame>,
) -> Result<(), &'static str> {
    let mut output = frames.clone();
    output.extend(resolved.iter().map(|(h, frame)| (*h, *frame)));
    if plan.contains(selected.handle) {
        let Value::Point(end) = super::value(staged, selected)? else {
            return Err("The block parameter frame is unavailable.");
        };
        output
            .get_mut(&selected.handle)
            .ok_or("The block parameter frame is unavailable.")?
            .end = end;
    }
    let axis = parameters
        .iter()
        .find(|p| p.handle == plan.axis())
        .ok_or("The block parameter frame is unavailable.")?;
    if super::value(staged, axis)? == Value::Flip(true) {
        let axis_frame = active
            .get(&axis.handle)
            .or_else(|| output.get(&axis.handle))
            .copied()
            .ok_or("The block parameter frame is unavailable.")?;
        plan.reflect_frames(&mut output, axis_frame)?;
    }
    for handle in plan.targets() {
        resolved.insert(handle, output[&handle]);
    }
    Ok(())
}

/// Put the requested input into the parameter's frame. Returns whether its base
/// point moves; the input keeps the end point alone.
fn request_frame(
    selected: &Parameter,
    input: &mut Value,
    frames: &mut std::collections::BTreeMap<Handle, ParameterFrame>,
) -> Result<bool, &'static str> {
    let mut base_changed = false;
    if let Value::Frame { base, end } = *input {
        if selected.flip {
            return Err("Use the Flip state for this parameter.");
        }
        let requested = ParameterFrame { base, end }.validate(selected)?;
        let previous = frames
            .get_mut(&selected.handle)
            .ok_or("The parameter frame is unavailable.")?;
        base_changed = requested.base.distance(previous.base) > 1e-10;
        previous.base = requested.base;
        previous.end = requested.end;
        *input = Value::Point(requested.end);
    } else if let Value::Point(end) = *input {
        if let Some(frame) = frames.get_mut(&selected.handle) {
            frame.end = end;
        }
    }
    Ok(base_changed)
}

/// Shift the pivots of actions whose parameter a Move action carried.
fn carry_action_bases(
    doc: &Document,
    def: Handle,
    parameters: &[Parameter],
    action_bases: &mut std::collections::BTreeMap<Handle, DVec3>,
    previous_frames: &std::collections::BTreeMap<Handle, ParameterFrame>,
    resolved_frames: &std::collections::BTreeMap<Handle, ParameterFrame>,
) {
    // Evaluation discounts the previous Move transport from a dependent
    // scale pivot. Persist the new transport alongside the resolved frame.
    let actions = super::actions(doc, def);
    for (handle, pivot) in action_bases {
        let Some((_, _, _, owner)) = actions.iter().find(|a| a.0 == *handle) else {
            continue;
        };
        let Some(p) = parameters.iter().find(|p| p.id == *owner) else {
            continue;
        };
        let carried = actions.iter().any(|(_, action, kind, _)| {
            *kind == Kind::Move
                && action.dependencies.contains(&p.handle)
                && action.action_ids.contains(owner)
        });
        if carried {
            if let (Some(old), Some(new)) = (
                previous_frames.get(&p.handle),
                resolved_frames.get(&p.handle),
            ) {
                *pivot += new.base - old.base;
            }
        }
    }
}

fn evaluate_input(
    doc: &Document,
    insert: Handle,
    parameter: Handle,
    input: Value,
    requested: Option<ParameterFrame>,
) -> Result<Option<Document>, &'static str> {
    let _texts = super::ReferenceTexts::enter(doc, insert);
    let def =
        definition(doc, insert).ok_or("Select a uniformly scaled dynamic block reference.")?;
    if let Some(plan) = super::flip_graph::Plan::new(doc, def) {
        let input = requested.map_or(input, |f| Value::Frame {
            base: f.base,
            end: f.end,
        });
        return plan.evaluate(
            super::ReferenceSite { doc, definition: def, insert },
            doc,
            parameter,
            input,
            false,
        );
    }
    let parameters = all_parameters(doc, def);
    let selected = parameters
        .iter()
        .find(|p| p.handle == parameter)
        .ok_or("The reference parameter is unavailable.")?;
    let mut evaluated = reference_evaluation_draft(doc, insert, def);
    let mut frames = load_frames(doc, &mut evaluated, insert, &parameters)?;
    let carriers = super::carry::carriers(doc, def, &parameters);
    let shown = frames.clone();
    unwind_carried(doc, &carriers, &parameters, &mut evaluated, &mut frames)?;
    let plan = super::flip_frames::Plan::new(doc, def);
    let shift = representation_offset(doc, insert, def);
    let unwind = |point: DVec3| {
        super::carry::unwind_point(doc, &carriers, &shown, parameter, point + shift)
    };
    let mut input = match requested {
        Some(frame) => Value::Frame {
            base: unwind(frame.base)?,
            end: unwind(frame.end)?,
        },
        None => match input {
            Value::Point(end) => Value::Point(unwind(end)?),
            input => input,
        },
    };
    if let Some(plan) = &plan {
        input = canonical_flip_input(
            plan,
            super::ReferenceSite { doc, definition: def, insert },
            &mut evaluated,
            &parameters,
            &mut frames,
            (parameter, input),
            false,
        )?;
    }
    let previous_frames = frames.clone();
    let base_changed = request_frame(selected, &mut input, &mut frames)?;
    let mut action_bases = update_action_bases(
        doc,
        insert,
        def,
        &parameters,
        &previous_frames,
        &frames,
        parameter,
    )?;
    let mut resolved_frames = std::collections::BTreeMap::new();
    let mut resolved_active = std::collections::BTreeMap::new();
    if !super::evaluate_framed(
        &mut evaluated,
        doc,
        def,
        parameter,
        input,
        super::FramedInput {
            frames: &frames,
            action_bases: &action_bases,
            base_changed,
            previous_frames: &previous_frames,
            resolved_frames: &mut resolved_frames,
            resolved_active: &mut resolved_active,
            managed_flip: plan.as_ref().map(|p| p.action),
            managed_flips: &[],
        },
    )? {
        return Ok(None);
    }
    let value = super::value(&evaluated, selected)?;
    if let Some(plan) = &plan {
        publish_flip_frames(
            plan,
            &evaluated,
            &parameters,
            selected,
            &frames,
            &mut resolved_frames,
            &resolved_active,
        )?;
    }
    let mut result = materialize(doc, insert, def, &evaluated)?;
    save_resolved_frames(&mut result, &parameters, insert, &resolved_frames)?;
    carry_action_bases(doc, def, &parameters, &mut action_bases, &previous_frames, &resolved_frames);
    save_action_bases(&mut result, insert, def, &action_bases)?;
    // Newly generated representation members (array copies) inherit the
    // definition's first-state invisibility; reapply this reference's
    // visibility state, as refresh does.
    if let Some(state) = super::representation::visibility_state(doc, doc, def, insert) {
        super::representation::apply_visibility(&mut result, def, insert, state)?;
    }
    if let Value::Point(end) = value {
        if plan.as_ref().is_some_and(|p| p.contains(parameter)) {
            return Ok(Some(result));
        }
        let base = resolved_frames
            .get(&parameter)
            .unwrap_or(&frames[&parameter])
            .base;
        save_frame(&mut result, insert, selected, ParameterFrame { base, end })?;
    } else {
        save(&mut result, insert, selected, value)?;
    }
    let evaluated_frame = |p: &Parameter| {
        if p.handle == parameter {
            return match value {
                Value::Point(end) => Some(ParameterFrame {
                    base: resolved_frames
                        .get(&parameter)
                        .unwrap_or(&frames[&parameter])
                        .base,
                    end,
                }),
                _ => None,
            };
        }
        resolved_frames.get(&p.handle).or(frames.get(&p.handle)).copied()
    };
    for (p, frame) in super::carry::wind(doc, &carriers, evaluated_frame)? {
        save_frame(&mut result, insert, &p, frame)?;
    }
    Ok(Some(result))
}

/// Carried parameters evaluate in their unrotated frame (see `carry`).
pub(super) fn unwind_carried(
    doc: &Document,
    carriers: &[super::carry::Carrier],
    parameters: &[Parameter],
    evaluated: &mut Document,
    frames: &mut std::collections::BTreeMap<Handle, ParameterFrame>,
) -> Result<(), &'static str> {
    super::carry::unwind(doc, carriers, frames)?;
    for p in parameters {
        if super::carry::is_carried(carriers, p.handle) {
            super::set_value(evaluated, p, Value::Point(frames[&p.handle].end))?;
        }
    }
    Ok(())
}

pub fn load_test_frames(
    doc: &Document,
    evaluated: &mut Document,
    insert: Handle,
    parameters: &[Parameter],
) -> Result<std::collections::BTreeMap<Handle, ParameterFrame>, &'static str> {
    let mut frames = std::collections::BTreeMap::new();
    for p in parameters {
        let (frame, value) = if p.flip {
            let f = test_frame(doc, insert, p).unwrap_or(ParameterFrame {
                base: p.base,
                end: p.end,
            });
            let v = test_value(doc, insert, p).unwrap_or(Value::Flip(false));
            (f, v)
        } else {
            let frame = test_frame(doc, insert, p).unwrap_or(ParameterFrame {
                base: p.base,
                end: p.end,
            });
            (frame, Value::Point(frame.end))
        };
        frames.insert(p.handle, frame);
        super::set_value(evaluated, p, value)?;
    }
    Ok(frames)
}

/// Evaluate a scratch reference while retaining its immutable definition baseline.
pub fn evaluate_test_value(
    doc: &Document,
    baseline: &Document,
    definition: Handle,
    insert: Handle,
    parameter: Handle,
    input: Value,
) -> Result<Option<Document>, &'static str> {
    if let Some(plan) = super::flip_graph::Plan::new(baseline, definition) {
        return plan.evaluate(
            super::ReferenceSite { doc, definition, insert },
            baseline,
            parameter,
            input,
            true,
        );
    }
    let parameters = all_parameters(baseline, definition);
    let selected = parameters
        .iter()
        .find(|p| p.handle == parameter)
        .ok_or("The test parameter is unavailable.")?;
    let mut staged = doc.clone();
    let mut frames = load_test_frames(doc, &mut staged, insert, &parameters)?;
    let plan = super::flip_frames::Plan::new(baseline, definition);
    let input = if let Some(plan) = &plan {
        canonical_flip_input(
            plan,
            super::ReferenceSite { doc, definition, insert },
            &mut staged,
            &parameters,
            &mut frames,
            (parameter, input),
            true,
        )?
    } else {
        input
    };
    let previous_frames = frames.clone();
    let mut base_changed = false;
    let input = match input {
        Value::Frame { base, end } => {
            if selected.flip {
                return Err("Use the Flip state for this parameter.");
            }
            let requested = ParameterFrame { base, end }.validate(selected)?;
            let previous = frames
                .get_mut(&parameter)
                .ok_or("The test frame is unavailable.")?;
            base_changed = previous.base.distance(requested.base) > 1e-10;
            previous.base = requested.base;
            previous.end = requested.end;
            Value::Point(requested.end)
        }
        Value::Point(end) => {
            if let Some(frame) = frames.get_mut(&parameter) {
                frame.end = end;
            }
            Value::Point(end)
        }
        value => value,
    };
    let action_bases = update_action_bases(
        doc,
        insert,
        definition,
        &parameters,
        &previous_frames,
        &frames,
        parameter,
    )?;
    let mut resolved_frames = std::collections::BTreeMap::new();
    let mut resolved_active = std::collections::BTreeMap::new();
    if !super::evaluate_framed(
        &mut staged,
        baseline,
        definition,
        parameter,
        input,
        super::FramedInput {
            frames: &frames,
            action_bases: &action_bases,
            base_changed,
            previous_frames: &previous_frames,
            resolved_frames: &mut resolved_frames,
            resolved_active: &mut resolved_active,
            managed_flip: plan.as_ref().map(|p| p.action),
            managed_flips: &[],
        },
    )? {
        return Ok(None);
    }
    let value = super::value(&staged, selected)?;
    if let Some(plan) = &plan {
        publish_flip_frames(
            plan,
            &staged,
            &parameters,
            selected,
            &frames,
            &mut resolved_frames,
            &resolved_active,
        )?;
    }
    save_resolved_frames(&mut staged, &parameters, insert, &resolved_frames)?;
    save_action_bases(&mut staged, insert, definition, &action_bases)?;
    if let Value::Point(end) = value {
        if !plan.as_ref().is_some_and(|p| p.contains(parameter)) {
            save_frame(
                &mut staged,
                insert,
                selected,
                ParameterFrame {
                    base: resolved_frames
                        .get(&parameter)
                        .unwrap_or(&frames[&parameter])
                        .base,
                    end,
                },
            )?;
        }
    } else {
        save(&mut staged, insert, selected, value)?;
    }
    let EntityType::Insert(reference) = staged
        .get_entity(insert)
        .ok_or("The test reference is unavailable.")?
    else {
        return Err("Select a test reference.");
    };
    let name = reference.block_name.clone();
    super::sync_representation(&mut staged, definition, &name)?;
    // Newly generated representation members (array copies) inherit the
    // definition's first-state invisibility; reapply this reference's
    // visibility state, as refresh does.
    if let Some(state) = super::representation::visibility_state(doc, doc, definition, insert) {
        super::representation::apply_visibility(&mut staged, definition, insert, state)?;
    }
    Ok(Some(staged))
}

/// Restore one reference without changing the definition or another reference.
pub fn reset(doc: &Document, insert: Handle) -> Result<Option<Document>, &'static str> {
    let def = doc
        .dynamic_definition_for_insert(insert)
        .ok_or("Select a dynamic block reference.")?;
    let def_name = doc
        .block_records
        .iter()
        .find(|record| record.handle == def)
        .map(|record| record.name.clone())
        .ok_or("The dynamic block definition is unavailable.")?;
    let is_anonymous = match doc.get_entity(insert) {
        Some(EntityType::Insert(ins)) => !ins.block_name.eq_ignore_ascii_case(&def_name),
        _ => return Err("Select a block reference."),
    };
    let rep_dict = doc
        .get_entity(insert)
        .and_then(|e| e.common().xdictionary_handle)
        .and_then(|xdict| entry(doc, xdict, "AcDbBlockRepresentation").ok().flatten());
    let has_rep_etag = doc.get_entity(insert).is_some_and(|entity| {
        entity
            .common()
            .extended_data
            .get_record("AcDbBlockRepETag")
            .is_some()
    });
    let has_canonical_inputs = doc.get_entity(insert).is_some_and(|entity| {
        entity
            .common()
            .extended_data
            .get_record(super::flip_graph::INPUTS)
            .is_some()
    });
    if !is_anonymous && rep_dict.is_none() && !has_rep_etag && !has_canonical_inputs {
        return Ok(None);
    }
    let mut result = doc.clone();
    if let Some(EntityType::Insert(ins)) = result.get_entity_mut(insert) {
        ins.block_name = def_name;
    }
    if let Some(rep_handle) = rep_dict {
        if let Some(xdict) = result
            .get_entity(insert)
            .and_then(|e| e.common().xdictionary_handle)
        {
            if let Some(ObjectType::Dictionary(dictionary)) = result.objects.get_mut(&xdict) {
                dictionary.entries.retain(|(_, h)| *h != rep_handle);
            }
        }
        remove_owned_cache(&mut result, rep_handle);
    }
    crate::entities::dispatch::set_entity_xdata(&mut result, insert, "AcDbBlockRepETag", None);
    clear_canonical_inputs(&mut result, insert);
    if crate::scene::block_visibility::parameter(&result, def).is_some() {
        update_attribute_visibility(&mut result, insert, 0);
    }
    Ok(Some(result))
}

pub fn reset_test(
    doc: &Document,
    baseline: &Document,
    def: Handle,
    insert: Handle,
) -> Result<Option<Document>, &'static str> {
    let EntityType::Insert(reference) = doc.get_entity(insert).ok_or("Missing block reference.")?
    else {
        return Err("Select a block reference.");
    };
    let name = reference.block_name.clone();
    let mut result = doc.clone();
    let parameters = all_parameters(baseline, def);
    for p in &parameters {
        let value = if p.flip {
            Value::Flip(false)
        } else {
            Value::Point(p.end)
        };
        super::set_value(&mut result, p, value)?;
        if cache(doc, insert, p.id)?.is_some() {
            if p.flip {
                save(&mut result, insert, p, value)?;
                save_frame(
                    &mut result,
                    insert,
                    p,
                    ParameterFrame {
                        base: p.base,
                        end: p.end,
                    },
                )?;
            } else {
                save_frame(
                    &mut result,
                    insert,
                    p,
                    ParameterFrame {
                        base: p.base,
                        end: p.end,
                    },
                )?;
            }
        }
    }
    super::rebuild(&mut result, baseline, def)?;
    super::sync_representation(&mut result, def, &name)?;
    clear_canonical_inputs(&mut result, insert);
    clear_action_bases(&mut result, insert, def)?;
    if let Some(parameter) =
        crate::scene::block_visibility::parameter(&result, def).map(|p| p.handle)
    {
        crate::scene::block_visibility::apply_state(&mut result, parameter, 0);
        super::representation::apply_visibility(&mut result, def, insert, 0)?;
    }
    let history = match table_history_owner(doc, insert)? {
        Some(owner) => entry(doc, owner, "ACAD_ENHANCEDBLOCKHISTORY")?,
        None => None,
    };
    clear_table_history(&mut result, insert, history)?;
    Ok((result != *doc).then_some(result))
}

fn clear_table_history(
    result: &mut Document,
    insert: Handle,
    history: Option<Handle>,
) -> Result<(), &'static str> {
    if let Some(history) = history {
        let owner = table_history_owner(result, insert)?
            .ok_or("The table history owner is unavailable.")?;
        if result.object_owner(history) != Some(owner) {
            return Err("The table history has an invalid owner.");
        }
        if let Some(ObjectType::Dictionary(dictionary)) = result.objects.get_mut(&owner) {
            dictionary.entries.retain(|(_, h)| *h != history);
        }
        remove_owned_cache(result, history);
    }
    Ok(())
}

/// The extension dictionaries of `entity` and of its attributes.
pub(in crate::scene) fn extension_dictionaries(
    entity: &EntityType,
) -> impl Iterator<Item = Handle> + '_ {
    let attributes = match entity {
        EntityType::Insert(insert) => &insert.attributes[..],
        _ => &[],
    };
    std::iter::once(entity.common().xdictionary_handle)
        .chain(attributes.iter().map(|a| a.common.xdictionary_handle))
        .flatten()
        .filter(|handle| !handle.is_null())
}

/// Take the extension dictionaries in `erased` that no object has any more
/// out of `document`, with everything in them (#5902).
pub(in crate::scene) fn remove_erased_dictionaries(
    document: &mut Document,
    erased: &rustc_hash::FxHashSet<Handle>,
) {
    let mut roots = erased.clone();
    roots.retain(|root| matches!(document.objects.get(root), Some(ObjectType::Dictionary(_))));
    if roots.is_empty() {
        return;
    }
    for entity in document.entities() {
        for used in extension_dictionaries(entity) {
            roots.remove(&used);
        }
    }
    // Undo gives handles back, so another object can have one of these now:
    // a dictionary whose owner is there is not an erased object's (#5965).
    let present = document.semantic_inventory_v1();
    roots.retain(|root| {
        document
            .object_owner(*root)
            .is_none_or(|owner| owner.is_null() || present.resolve(owner).is_none())
    });
    let gone = remove_owned_caches(document, roots);
    // The list of all fields names none that went.
    let lists: Vec<Handle> = document
        .objects
        .iter()
        .filter(|(_, object)| {
            matches!(object, ObjectType::FieldList(list) if list.fields.iter().any(|h| gone.contains(h)))
        })
        .map(|(handle, _)| *handle)
        .collect();
    for list in lists {
        if let Some(ObjectType::FieldList(list)) = document.objects.get_mut(&list) {
            list.fields.retain(|field| !gone.contains(field));
        }
    }
}

pub(super) fn remove_owned_cache(result: &mut Document, root: Handle) {
    remove_owned_caches(result, [root]);
}

/// Remove `roots` and every object under them; the handles that went.
fn remove_owned_caches(
    result: &mut Document,
    roots: impl IntoIterator<Item = Handle>,
) -> std::collections::BTreeSet<Handle> {
    let mut owned: std::collections::BTreeSet<Handle> = roots.into_iter().collect();
    loop {
        let children = result
            .objects
            .keys()
            .copied()
            .filter(|h| {
                !owned.contains(h)
                    && result
                        .object_owner(*h)
                        .is_some_and(|owner| owned.contains(&owner))
            })
            .collect::<Vec<_>>();
        if children.is_empty() {
            break;
        }
        owned.extend(children);
    }
    for &handle in &owned {
        let applications = result
            .object_xdata(handle)
            .map(|data| {
                data.records()
                    .iter()
                    .map(|record| record.application_name.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for application in applications {
            result.remove_object_xdata_record(handle, &application);
        }
        result.block_representations.remove(&handle);
        result.block_visibility_params.remove(&handle);
        result.fields.remove(&handle);
        result.objects.remove(&handle);
    }
    owned
}

fn table_history_owner(doc: &Document, insert: Handle) -> Result<Option<Handle>, &'static str> {
    let Some(mut owner) = doc.extension_dictionary_handle(insert) else {
        return Ok(None);
    };
    for key in ["AcDbBlockRepresentation", "AppDataCache"] {
        let Some(child) = entry(doc, owner, key)? else {
            return Ok(None);
        };
        owner = child;
    }
    Ok(Some(owner))
}

pub fn table_history_row(
    doc: &Document,
    insert: Handle,
    view: &crate::scene::block_properties_table::TableView,
) -> Option<usize> {
    let owner = table_history_owner(doc, insert).ok()??;
    let handle = entry(doc, owner, "ACAD_ENHANCEDBLOCKHISTORY").ok()??;
    let ObjectType::XRecord(record) = doc.objects.get(&handle)? else {
        return None;
    };
    let entries = &record.entries;
    if entries.first()?.code != 1070
        || entries[0].value != XRecordValue::Int16(3)
        || entries.get(1)?.code != 1071
        || entries[1].value
            != XRecordValue::Int32(view.table.parameter.parameter.element.eval.node_id)
        || entries.get(3)?.code != 70
    {
        return None;
    }
    let XRecordValue::Int16(row) = entries[3].value else {
        return None;
    };
    usize::try_from(row)
        .ok()
        .filter(|row| *row < view.rows.len())
}

pub fn evaluate_table_row(
    doc: &Document,
    insert: Handle,
    columns: &[crate::scene::block_properties_table::Column],
    row: usize,
) -> Result<Option<Document>, &'static str> {
    evaluate_table_row_context(doc, None, insert, columns, row)
}

pub fn evaluate_test_table_row(
    doc: &Document,
    baseline: &Document,
    insert: Handle,
    columns: &[crate::scene::block_properties_table::Column],
    row: usize,
) -> Result<Option<Document>, &'static str> {
    evaluate_table_row_context(doc, Some(baseline), insert, columns, row)
}

fn evaluate_table_row_context(
    doc: &Document,
    baseline: Option<&Document>,
    insert: Handle,
    columns: &[crate::scene::block_properties_table::Column],
    row: usize,
) -> Result<Option<Document>, &'static str> {
    let def =
        definition(doc, insert).ok_or("Select a uniformly scaled dynamic block reference.")?;
    let view = crate::scene::block_properties_table::table(doc, def)?
        .ok_or("The Block Properties Table is unavailable.")?;
    let values = view
        .rows
        .get(row)
        .ok_or("The selected table row is unavailable.")?;
    let reflects_parameters =
        super::flip_graph::Plan::for_rebuild(baseline.unwrap_or(doc), def).is_some();
    let mut staged = doc.clone();
    for (column, value) in columns.iter().zip(values) {
        let p = all_parameters(&staged, def)
            .into_iter()
            .find(|p| p.handle == column.handle)
            .ok_or("The table parameter is unavailable.")?;
        let current_frame = if baseline.is_some() {
            test_frame(&staged, insert, &p)?
        } else {
            frame(&staged, insert, &p)?
        };
        let base = current_frame.base;
        let input = if column.connection_name.eq_ignore_ascii_case("UpdatedAngle") {
            Value::Point(
                base + DVec3::new(value.cos(), value.sin(), 0.0) * current_frame.end.distance(base),
            )
        } else {
            let axis = if p.polar || (p.linear && reflects_parameters) {
                (current_frame.end - base).normalize()
            } else {
                (p.end - p.base).normalize()
            };
            Value::Point(base + axis * *value)
        };
        let next = if let Some(baseline) = baseline {
            evaluate_test_value(&staged, baseline, def, insert, p.handle, input)?
        } else {
            evaluate_value(&staged, insert, p.handle, input)?
        };
        if let Some(next) = next {
            staged = next;
        }
    }
    write_table_history(&mut staged, insert, &view, row)?;
    Ok(Some(staged))
}

fn write_table_history(
    doc: &mut Document,
    insert: Handle,
    view: &crate::scene::block_properties_table::TableView,
    row: usize,
) -> Result<(), &'static str> {
    let mut owner = doc.ensure_extension_dictionary(insert);
    for key in ["AcDbBlockRepresentation", "AppDataCache"] {
        owner = ensure_dictionary(doc, owner, key)?;
    }
    let def = doc
        .dynamic_definition_for_insert(insert)
        .ok_or("The block definition is unavailable.")?;
    let table_eval = view.table.parameter.parameter.element.eval.node_id;
    let mut entries = vec![
        XRecordEntry::int16(1070, 3),
        XRecordEntry::int32(1071, table_eval),
        XRecordEntry::new(300, XRecordValue::String("Block Table1".into())),
        XRecordEntry::int16(70, row as i16),
        XRecordEntry::int16(1070, -1),
    ];
    let params = all_parameters(doc, def);
    for (column, value) in view.columns.iter().zip(
        view.rows
            .get(row)
            .ok_or("The selected table row is unavailable.")?,
    ) {
        let p = params
            .iter()
            .find(|p| p.handle == column.handle)
            .ok_or("The table parameter is unavailable.")?;
        entries.push(XRecordEntry::int32(1071, p.id));
        entries.push(XRecordEntry::new(300, XRecordValue::String(p.name.clone())));
        entries.push(XRecordEntry::double(40, *value));
    }
    entries.push(XRecordEntry::int16(1070, -2));
    let h = if let Some(h) = entry(doc, owner, "ACAD_ENHANCEDBLOCKHISTORY")? {
        h
    } else {
        doc.allocate_handle()
    };
    let mut rec = XRecord::named("ACAD_ENHANCEDBLOCKHISTORY");
    rec.handle = h;
    rec.owner = owner;
    rec.reactors.push(owner);
    rec.cloning_flags = document::objects::DictionaryCloningFlags::KeepExisting;
    rec.entries = entries;
    doc.objects.insert(h, ObjectType::XRecord(rec));
    if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&owner) {
        if !d
            .entries
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("ACAD_ENHANCEDBLOCKHISTORY"))
        {
            d.add_entry("ACAD_ENHANCEDBLOCKHISTORY", h);
        }
    }
    Ok(())
}

/// Refresh existing evaluated references after an authoring change.
pub fn refresh(doc: &Document, def: Handle) -> Result<Document, &'static str> {
    refresh_after_edit(doc, doc, def)
}

pub fn refresh_after_edit(
    doc: &Document,
    before: &Document,
    def: Handle,
) -> Result<Document, &'static str> {
    if authoring::graph(doc, def)?.is_none() {
        return Ok(doc.clone());
    }
    let mut staged = doc.clone();
    authoring::tag_members(&mut staged, def);
    let inserts = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Insert(i)
                if doc.dynamic_definition_for_insert(i.common.handle) == Some(def)
                    && doc
                        .block_records
                        .get(&i.block_name)
                        .is_some_and(|b| b.handle != def) =>
            {
                Some(i.common.handle)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    for &insert in &inserts {
        migrate_action_bases(&mut staged, before, insert, def)?;
    }
    let previous_plan = super::flip_graph::Plan::for_rebuild(before, def);
    let plan = super::flip_graph::Plan::for_rebuild(&staged, def);
    if plan.is_some() || previous_plan.is_some() && !inserts.is_empty() {
        let plan = match plan {
            Some(plan) => plan,
            None => super::flip_graph::Plan::exit(&staged, def)?,
        };
        let leaving = !plan.retains_inputs();
        for insert in inserts {
            let state = super::representation::visibility_state(&staged, before, def, insert);
            let has_inputs = |doc: &Document| {
                doc.get_entity(insert).is_some_and(|entity| {
                    entity
                        .common()
                        .extended_data
                        .get_record(super::flip_graph::INPUTS)
                        .is_some()
                })
            };
            staged = if leaving && !has_inputs(&staged) && has_inputs(before) {
                // A live editor edit already published native frames.
                plan.refresh(&staged, &staged, def, insert, None)?
            } else {
                plan.refresh(&staged, before, def, insert, previous_plan.as_ref())?
            };
            if let Some(state) = state {
                super::representation::apply_visibility(&mut staged, def, insert, state)?;
            }
        }
        return Ok(staged);
    }
    if inserts.iter().any(|insert| {
        doc.get_entity(*insert).is_some_and(|entity| {
            entity
                .common()
                .extended_data
                .get_record(super::flip_graph::INPUTS)
                .is_some()
        })
    }) {
        return Err(super::flip_graph::FRAME_ERROR);
    }
    let has_chain = super::chains::Graph::new(before, def)?
        .receivers()
        .next()
        .is_some()
        || super::chains::Graph::new(doc, def)?
            .receivers()
            .next()
            .is_some();
    let previous_parameters = if has_chain {
        all_parameters(before, def)
    } else {
        Vec::new()
    };
    for insert in inserts {
        let _texts = super::ReferenceTexts::enter(&staged, insert);
        let mut evaluated = staged.clone();
        let parameters = all_parameters(&staged, def);
        let mut frames = load_frames(&staged, &mut evaluated, insert, &parameters)?;
        let carriers = super::carry::carriers(&staged, def, &parameters);
        unwind_carried(&staged, &carriers, &parameters, &mut evaluated, &mut frames)?;
        let previous_frames = previous_parameters
            .iter()
            .map(|p| {
                let previous = match frame(before, insert, p) {
                    Err(_) if p.flip => Ok(ParameterFrame {
                        base: p.base,
                        end: p.end,
                    }),
                    previous => previous,
                };
                previous.map(|frame| (p.handle, frame))
            })
            .collect::<Result<std::collections::BTreeMap<_, _>, _>>()?;
        let previous_values = previous_frames.iter().map(|(h, f)| (*h, f.end)).collect();
        let action_bases = load_action_bases(&staged, insert, def)?;
        let resolved_frames = super::rebuild_framed(
            &mut evaluated,
            &staged,
            def,
            &frames,
            Some(&action_bases),
            has_chain.then_some(super::RebuildInputs {
                document: before,
                frames: &previous_frames,
                values: &previous_values,
                requested: &std::collections::BTreeSet::new(),
                migrated_inputs: None,
            }),
        )?;
        let state = super::representation::visibility_state(&staged, before, def, insert);
        staged = materialize(&staged, insert, def, &evaluated)?;
        save_resolved_frames(&mut staged, &parameters, insert, &resolved_frames)?;
        let shown = super::carry::wind(&staged, &carriers, |p| {
            resolved_frames.get(&p.handle).or(frames.get(&p.handle)).copied()
        })?;
        for (p, frame) in shown {
            save_frame(&mut staged, insert, &p, frame)?;
        }
        save_action_bases(&mut staged, insert, def, &action_bases)?;
        if let Some(state) = state {
            super::representation::apply_visibility(&mut staged, def, insert, state)?;
        }
    }
    Ok(staged)
}

pub fn materialize(
    doc: &Document,
    insert: Handle,
    def: Handle,
    evaluated: &Document,
) -> Result<Document, &'static str> {
    let mut scene = crate::scene::Scene::new();
    scene.session.document = doc.clone();
    authoring::tag_members(&mut scene.session.document, def);
    scene.dynamic_representation(insert);
    let Some(EntityType::Insert(reference)) = scene.session.document.get_entity(insert) else {
        return Err("Missing block reference.");
    };
    let name = reference.block_name.clone();
    if scene
        .session.document
        .block_records
        .get(&name)
        .is_none_or(|b| b.handle == def)
    {
        return Err("Could not isolate the dynamic block reference.");
    }
    super::representation::reconcile(&mut scene, def, &name, evaluated)?;
    if let Some((_, basepoint)) =
        crate::scene::block_basepoint::parameter(evaluated, def).filter(|(handle, basepoint)| {
            let id = basepoint.parameter.parameter.element.eval.node_id;
            super::actions(evaluated, def)
                .iter()
                .any(|(_, action, kind, _)| {
                    matches!(kind, Kind::Stretch | Kind::Flip | Kind::PolarStretch)
                        && action.dependencies.contains(handle)
                        && action.action_ids.contains(&id)
                })
        })
    {
        let Some(EntityType::Insert(original)) = doc.get_entity(insert) else {
            return Err("Missing block reference.");
        };
        let old = crate::scene::render_graph::block_base_point(doc, &original.block_name)
            + native(representation_offset(doc, insert, def));
        let source_name = doc
            .block_records
            .iter()
            .find(|b| b.handle == def)
            .ok_or("The block definition is no longer available.")?
            .name
            .as_str();
        let def_origin = crate::scene::render_graph::block_base_point(doc, source_name);
        let param_location = basepoint.point;
        let evaluated_origin = match crate::scene::block_basepoint::parameter(doc, def) {
            Some((_, baseline_bp)) => def_origin + (param_location - baseline_bp.point),
            None => def_origin,
        };
        let delta = v(evaluated_origin - old);
        let scale = DVec3::new(original.x_scale(), original.y_scale(), original.z_scale());
        // The INSERT point is stored in its own OCS. Moving it with the
        // evaluated origin keeps the transformed block geometry in place.
        let position = v(original.insert_point)
            + glam::DQuat::from_rotation_z(original.rotation) * (scale * delta);
        if !position.is_finite() {
            return Err("The parameter value produces non-finite geometry.");
        }
        let Some(EntityType::Insert(reference)) = scene.session.document.get_entity_mut(insert) else {
            return Err("Missing block reference.");
        };
        reference.insert_point = native(position);
        let id = basepoint.parameter.parameter.element.eval.node_id;
        if let Some(handle) = cache(&scene.session.document, insert, id)? {
            let Some(ObjectType::XRecord(record)) = scene.session.document.objects.get_mut(&handle) else {
                return Err("The reference contains an invalid parameter record.");
            };
            let mut points = record
                .entries
                .iter_mut()
                .filter(|entry| matches!(entry.value, XRecordValue::Point3D(..)));
            let point = points
                .next()
                .filter(|_| record.entries_complete && points.next().is_none())
                .ok_or("The reference parameter cache has no finite endpoint.")?;
            let value = XRecordValue::Point3D(param_location.x, param_location.y, param_location.z);
            if point.value != value {
                point.value = value;
                record.raw_data.clear();
                record.raw_dwg_data = None;
            }
        }
    }
    update_attribute_positions(doc, &mut scene.session.document, insert);
    Ok(scene.session.document)
}

// ATTRIBs live in drawing coordinates and retain their own value and handle.
// Compare the two evaluated placements so unrelated edits keep manual offsets.
fn update_attribute_positions(before: &Document, after: &mut Document, insert: Handle) {
    let Some(EntityType::Insert(old)) = before.get_entity(insert) else {
        return;
    };
    if old.attributes.is_empty() {
        return;
    }
    let Some(EntityType::Insert(new)) = after.get_entity(insert) else {
        return;
    };
    let mut previous = crate::scene::Scene::attributes_from_definitions(before, old, |_| None);
    let mut current = crate::scene::Scene::attributes_from_definitions(after, new, |_| None);
    let Some(EntityType::Insert(reference)) = after.get_entity_mut(insert) else {
        return;
    };
    let mut moved = Vec::new();
    for attribute in &mut reference.attributes {
        let Some(from) = previous
            .iter()
            .position(|a| a.tag.eq_ignore_ascii_case(&attribute.tag))
        else {
            continue;
        };
        let Some(to) = current
            .iter()
            .position(|a| a.tag.eq_ignore_ascii_case(&attribute.tag))
        else {
            continue;
        };
        let from = previous.remove(from);
        let to = current.remove(to);
        moved.push((
            attribute.clone(),
            v(to.insertion_point - from.insertion_point),
            to.rotation - from.rotation,
        ));
        attribute.insertion_point =
            attribute.insertion_point + (to.insertion_point - from.insertion_point);
        attribute.alignment_point =
            attribute.alignment_point + (to.alignment_point - from.alignment_point);
        attribute.rotation += to.rotation - from.rotation;
    }
    // The drawing also keeps each ATTRIB as an entity of its own, which is
    // what gets drawn: give it the moved placement too.
    let attributes = reference.attributes.clone();
    for attribute in attributes {
        if let Some(stored @ EntityType::AttributeEntity(_)) =
            after.get_entity_mut(attribute.common.handle)
        {
            *stored = EntityType::AttributeEntity(Box::new(attribute));
        }
    }
    // An annotative attribute is drawn at its per-scale placements: they turn
    // about the attribute and move with it.
    for (before, shift, turn) in moved {
        use crate::entities::transform::EntityTransform;
        let center = v(before.insertion_point);
        let before = [before];
        if turn.abs() > 1e-12 {
            crate::scene::annotative::transform_insert_attribute_contexts(
                after,
                &before,
                &EntityTransform::Rotate {
                    center,
                    axis: DVec3::Z,
                    angle_rad: turn,
                },
            );
        }
        if shift.length() > 1e-12 {
            crate::scene::annotative::transform_insert_attribute_contexts(
                after,
                &before,
                &EntityTransform::Translate(shift),
            );
        }
    }
}

pub(super) fn save_resolved_frames(
    doc: &mut Document,
    parameters: &[Parameter],
    insert: Handle,
    frames: &std::collections::BTreeMap<Handle, ParameterFrame>,
) -> Result<(), &'static str> {
    for p in parameters {
        if let Some(frame) = frames.get(&p.handle) {
            save_frame(doc, insert, p, *frame)?;
        }
    }
    Ok(())
}
