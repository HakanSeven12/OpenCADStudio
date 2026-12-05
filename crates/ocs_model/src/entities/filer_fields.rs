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

fn record(entity: &EntityType) -> Option<FilerRecord> {
    match entity {
        EntityType::Unknown(unknown) => unknown.filer_record(),
        EntityType::Extended(extended) => match &extended.data {
            document::entities::ExtendedEntityData::Arch(data) => data.filer_record(),
            _ => None,
        },
        _ => None,
    }
}

fn set_record(entity: &mut EntityType, record: &FilerRecord) -> bool {
    match entity {
        EntityType::Unknown(unknown) => unknown.set_filer_record(record),
        EntityType::Extended(extended) => match &mut extended.data {
            document::entities::ExtendedEntityData::Arch(data) => data.set_filer_record(record),
            _ => false,
        },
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

/// The record's fields, texts and handle references, when `entity` is kept
/// as a raw record the codec decodes.
pub fn section(entity: &EntityType) -> Option<PropSection> {
    let record = record(entity)?;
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
            value: PropValue::PlainText(text.clone()),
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
