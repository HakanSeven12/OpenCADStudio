//! The typed fields the codec decodes from an entity it keeps as a raw DWG
//! record (an unknown class, an Arch/Civil entity), as Properties rows.
//! Named fields show their name; the rest show their index and bit code.

use crate::t;
use document::io::dwg::filer_record::{FilerRecord, FilerValue};
use document::EntityType;

use crate::entities::common::ro_prop;
use crate::entities::object::{PropSection, PropValue, Property};

const PREFIX: &str = "filer_";
/// The most field and text rows shown.
const ROWS: usize = 256;
/// The largest raw record read field by field. Reading goes bit by bit, so
/// its time and memory follow the record: most records are a few kilobytes,
/// while a TIN surface's triangulation or a point cloud's points run to tens
/// of megabytes, and reading those froze the application for the better part
/// of a minute whenever the Properties panel showed one.
const LIMIT: usize = 256 * 1024;

/// The raw DWG record `entity` keeps.
fn raw_record(entity: &EntityType) -> Option<&[u8]> {
    match entity {
        EntityType::Unknown(unknown) => unknown.raw_dwg_data.as_deref(),
        EntityType::Extended(extended) => extended
            .data
            .toolset_record()
            .and_then(|(_, data)| data.raw_dwg_data.as_deref()),
        _ => None,
    }
}

fn record(entity: &EntityType) -> Option<FilerRecord> {
    if raw_record(entity).is_some_and(|raw| raw.len() > LIMIT) {
        return None;
    }
    match entity {
        EntityType::Unknown(unknown) => unknown.filer_record(),
        EntityType::Extended(extended) => {
            extended.data.toolset_record().and_then(|(_, data)| data.filer_record())
        }
        _ => None,
    }
}

fn set_record(entity: &mut EntityType, record: &FilerRecord) -> bool {
    match entity {
        EntityType::Unknown(unknown) => unknown.set_filer_record(record),
        EntityType::Extended(extended) => extended
            .data
            .toolset_record_mut()
            .is_some_and(|(_, data)| data.set_filer_record(record)),
        _ => false,
    }
}

/// Row id `filer_<index>`, interned: a Properties field id is `&'static str`.
/// Indices count the fields, then the texts.
fn field_id(index: usize) -> &'static str {
    static IDS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut ids = IDS.lock().unwrap_or_else(|e| e.into_inner());
    while ids.len() <= index {
        let id = format!("{PREFIX}{}", ids.len());
        ids.push(Box::leak(id.into_boxed_str()));
    }
    ids[index]
}

/// Whether `entity` is a grading record: its fields show but are not
/// written here, a field changed alone leaving its site's faces and
/// container out of step with it.
fn read_only(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Extended(x) if x.data.toolset_record().is_some_and(|(_, d)| d.dxf_name == "AECC_GRADING"))
}

/// The record's fields, texts and handle references, when `entity` is kept
/// as a raw record the codec decodes.
pub fn section(entity: &EntityType) -> Option<PropSection> {
    // A COGO point's record is a pointer into the drawing's point database:
    // its number, position and styles show as the point's own rows, and a
    // raw field changed here loses the point.
    if let EntityType::Extended(extended) = entity {
        if let Some((_, data)) = extended.data.toolset_record() {
            if data.dxf_name == "AECC_COGO_POINT" {
                return None;
            }
        }
    }
    // A record too large to read shows its size where its fields would be.
    if let Some(raw) = raw_record(entity).filter(|raw| raw.len() > LIMIT) {
        let size = raw.len() as f64 / (1024.0 * 1024.0);
        return Some(PropSection {
            title: t!("Record Fields").into_owned(),
            props: vec![ro_prop(t!("Size").as_ref(), "filer_more", format!("{size:.1} MB"))],
        });
    }
    let record = record(entity)?;
    let fixed = read_only(entity);
    let mut props = Vec::new();
    for (index, field) in record.fields.iter().enumerate() {
        let (code, value) = match field.value {
            FilerValue::Bit(value) => ("B", value.to_string()),
            FilerValue::Long(value) => ("BL", value.to_string()),
            FilerValue::Double(value) => ("BD", value.to_string()),
        };
        let label = if field.name.is_empty() {
            format!("#{index} {code}")
        } else {
            field.name.clone()
        };
        let id = field_id(index);
        let value = match field.value {
            _ if fixed => PropValue::ReadOnly(value),
            FilerValue::Bit(value) => PropValue::BoolToggle { field: id, value },
            _ => PropValue::PlainText(value),
        };
        props.push(Property { label, field: id, value });
    }
    let texts = record.fields.len();
    for (index, text) in record.texts.iter().enumerate() {
        let index = texts + index;
        props.push(Property {
            label: format!("#{index} TV"),
            field: field_id(index),
            value: if fixed { PropValue::ReadOnly(text.clone()) } else { PropValue::PlainText(text.clone()) },
        });
    }
    // ponytail: a long record (a vehicle tracking path has ~9000 values)
    // shows its first rows only; paging when the rest need editing here.
    let rows = record.fields.len() + record.texts.len();
    if rows > ROWS {
        props.truncate(ROWS);
        props.push(ro_prop("…", "filer_more", format!("+{}", rows - ROWS)));
    }
    for (index, reference) in record.references.iter().enumerate() {
        props.push(ro_prop(
            &format!("H{index} ({:X})", reference.code),
            "filer_reference",
            format!("{:X}", reference.handle),
        ));
    }
    Some(PropSection {
        title: t!("Record Fields").into_owned(),
        props,
    })
}

/// Write row `field` of the entity's raw record from `value` ("toggle" flips
/// a bit). Whether `field` is such a row: a value that does not parse is
/// still consumed, and leaves the record as it was.
pub fn apply(entity: &mut EntityType, field: &str, value: &str) -> bool {
    let Some(index) = field
        .strip_prefix(PREFIX)
        .and_then(|index| index.parse::<usize>().ok())
    else {
        return false;
    };
    if read_only(entity) {
        return true;
    }
    let Some(mut record) = record(entity) else {
        return false;
    };
    let parsed = match record.fields.get(index).map(|field| field.value) {
        Some(FilerValue::Bit(bit)) => Some(FilerValue::Bit(match value.trim() {
            "toggle" => !bit,
            other => matches!(other, "1" | "true"),
        })),
        Some(FilerValue::Long(_)) => value.trim().parse().ok().map(FilerValue::Long),
        Some(FilerValue::Double(_)) => value.trim().parse().ok().map(FilerValue::Double),
        None => {
            if let Some(text) = record.texts.get_mut(index - record.fields.len()) {
                *text = value.to_string();
                set_record(entity, &record);
            }
            return true;
        }
    };
    if let Some(parsed) = parsed {
        record.fields[index].value = parsed;
        set_record(entity, &record);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A TIN surface keeping `raw` as its record.
    fn surface(raw: Option<Vec<u8>>) -> EntityType {
        let mut data = document::classes::ToolsetEntity::from_parts("AECC_TIN_SURFACE", "", None);
        data.raw_dwg_data = raw;
        EntityType::Extended(Box::new(document::entities::ExtendedEntity {
            common: document::entities::EntityCommon::default(),
            data: document::entities::ExtendedEntityData::Civil(data),
        }))
    }

    fn size_rows(entity: &EntityType) -> Vec<String> {
        section(entity)
            .map(|section| section.props)
            .unwrap_or_default()
            .into_iter()
            .filter(|property| property.field == "filer_more")
            .map(|property| match property.value {
                PropValue::ReadOnly(text) => text,
                other => panic!("the size is a read-only row, not {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_record_past_the_limit_shows_its_size_instead_of_its_fields() {
        let entity = surface(Some(vec![0u8; 64 * 1024 * 1024]));
        assert_eq!(size_rows(&entity), ["64.0 MB"]);
        // No row is shown to edit, and none can be written through.
        let mut entity = entity;
        assert!(!apply(&mut entity, "filer_0", "1"));
    }

    #[test]
    fn a_record_within_the_limit_is_read_as_before() {
        for raw in [None, Some(vec![0u8; LIMIT]), Some(vec![0u8; 32])] {
            assert!(size_rows(&surface(raw)).is_empty());
        }
        assert!(size_rows(&surface(Some(vec![0u8; LIMIT + 1]))).len() == 1);
    }
}
