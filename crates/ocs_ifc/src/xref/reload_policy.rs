//! A persisted decision per logical IFC reference, independent of generator IDs.
//! Instances carry the same record; conflicting or damaged records fail closed.
// SPDX-License-Identifier: GPL-3.0-or-later
use document::{
    tables::AppId,
    xdata::{ExtendedDataRecord, XDataValue},
    Document, EntityType, Handle,
};

pub const APPLICATION: &str = "OPENAEC_IFC_XREF_RELOAD";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Legacy,
    Current,
}

fn instances(doc: &Document, block: Handle) -> Result<Vec<Handle>, String> {
    let b = doc
        .block_records
        .iter()
        .find(|b| b.handle == block)
        .ok_or("Missing IFC reference")?;
    if !(b.flags.is_xref || b.flags.is_xref_overlay)
        || !std::path::Path::new(&b.xref_path)
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("ifc"))
    {
        return Err("Method choice requires an IFC external reference".into());
    }
    let handles: Vec<_> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Insert(i) if i.block_name.eq_ignore_ascii_case(&b.name) => {
                Some(i.common.handle)
            }
            _ => None,
        })
        .collect();
    if handles.is_empty() {
        return Err("IFC reference has no placed instance".into());
    }
    Ok(handles)
}

pub fn choice(doc: &Document, block: Handle) -> Result<Option<Choice>, String> {
    let mut common = None;
    for handle in instances(doc, block)? {
        let Some(EntityType::Insert(i)) = doc.get_entity(handle) else {
            return Err("Missing IFC instance".into());
        };
        let next = match i.common.extended_data.get_record(APPLICATION) {
            None => None,
            Some(r) => match r.values.as_slice() {
                [XDataValue::String(version), XDataValue::String(value)] if version == "1" => {
                    Some(match value.as_str() {
                        "legacy" => Choice::Legacy,
                        "current" => Choice::Current,
                        _ => return Err("Unsupported IFC reload choice".into()),
                    })
                }
                _ => return Err("Damaged IFC reload choice".into()),
            },
        };
        if common.is_some_and(|c| c != next) {
            return Err("Conflicting reload choices for IFC instances".into());
        }
        common = Some(next);
    }
    Ok(common.flatten())
}

/// Stage this on the consumer's candidate document, together with a SUCCESSFUL
/// regeneration. A failed operation must never remember a new choice.
pub fn set_choice(doc: &mut Document, block: Handle, value: Choice) -> Result<(), String> {
    choice(doc, block)?;
    let handles = instances(doc, block)?;
    if doc.app_ids.get(APPLICATION).is_none() {
        let mut app = AppId::new(APPLICATION);
        app.handle = doc.allocate_handle();
        doc.app_ids.add(app).map_err(|e| e.to_string())?;
    }
    for h in handles {
        let Some(EntityType::Insert(i)) = doc.get_entity_mut(h) else {
            unreachable!("validated IFC instance");
        };
        let mut record = ExtendedDataRecord::new(APPLICATION);
        record.add_value(XDataValue::String("1".into()));
        record.add_value(XDataValue::String(
            match value {
                Choice::Legacy => "legacy",
                Choice::Current => "current",
            }
            .into(),
        ));
        i.common.extended_data.upsert_record(record);
    }
    Ok(())
}
