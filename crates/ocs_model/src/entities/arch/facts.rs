//! What the Properties panel tells of building services, mechanical and plant
//! objects besides the sizes it edits.

use super::{mep, object_record};
use crate::entities::common::{format_length, ro_prop};
use crate::entities::object::Property;
use crate::t;
use document::classes::aec::mep::{Run, Section};
use document::classes::aec::AecRecord;
use document::classes::mechanical::{Balloon, BomRow, DataEntry, Datum, DetailSymbol, PartReference, SectionSymbol};
use document::classes::plant::{Beam, SchematicAsset, SchematicLine};
use document::types::Handle;
use document::Document;

/// Whether the sizes in the record of the class can be changed alone: others
/// hold a shape or a picture made for them.
pub(super) fn resizable(class: &str) -> bool {
    class.starts_with("AecDb") || matches!(class, "AcPpDb3dPipe" | "AcPpDb3dStructureAnchorage")
}

/// A length to read, in the units of the drawing.
pub(super) fn length(label: &str, row: &'static str, value: f64) -> Property {
    ro_prop(label, row, format_length(value))
}

pub(super) fn of(document: &Document, handle: Handle, record: &AecRecord) -> Vec<Property> {
    let mut props = Vec::new();
    let mut text = |label: &str, row: &'static str, value: &str| {
        if !value.is_empty() {
            props.push(ro_prop(label, row, value));
        }
    };
    let data = |entry: Option<Handle>| DataEntry::of(&object_record(document, entry?)?);
    match record.class_name.as_str() {
        "AcmPartRef" => {
            let entry = PartReference::of(record).and_then(|part| data(part.data_entry));
            for (name, value) in entry.iter().flat_map(|entry| &entry.attributes) {
                text(name, "arch_part", value);
            }
        }
        "AcmBalloon" => {
            let rows = Balloon::of(record).map(|balloon| balloon.rows).unwrap_or_default();
            for row in rows.iter().filter_map(|row| BomRow::of(&object_record(document, *row)?)) {
                text(&t!("Item"), "arch_item", &row.item);
                let entry = data(row.data_entry);
                for (name, value) in entry.iter().flat_map(|entry| &entry.attributes) {
                    text(name, "arch_part", value);
                }
            }
        }
        "AcmDatumId" | "AcmId" => {
            if let Some(datum) = Datum::of(record) {
                text(&t!("Name"), "arch_name", &datum.text);
            }
        }
        "AmdtSectionSym" => {
            let names = SectionSymbol::of(record).map(|symbol| symbol.names).unwrap_or_default();
            text(&t!("Name"), "arch_name", names.first().map_or("", |(name, _)| name));
        }
        "AmdtDetailSym" => {
            if let Some(symbol) = DetailSymbol::of(record) {
                text(&t!("Name"), "arch_name", &symbol.name);
                props.push(length(&t!("Radius"), "arch_radius", symbol.radius));
            }
        }
        "AcPpLineSegment" => {
            if let Some(line) = SchematicLine::of(record) {
                text(&t!("Kind"), "arch_kind", &line.class);
                text(&t!("Tag"), "arch_tag", &line.tag);
            }
        }
        "AcPpAsset" | "AcPpDynamicOffPage" => {
            if let Some(asset) = SchematicAsset::of(record) {
                text(&t!("Kind"), "arch_kind", &asset.class);
                text(&t!("Tag"), "arch_tag", &asset.tag);
            }
        }
        class if class.starts_with("AcPpDb3dStructure") => {
            if let Some(beam) = Beam::of(record) {
                text(&t!("Profile"), "arch_profile", &beam.shape.name);
                props.push(length(&t!("Length"), "arch_length", (beam.end - beam.start).length()));
            }
            if let Some(material) = record.text("material").filter(|material| !material.is_empty()) {
                props.push(ro_prop(&t!("Material"), "arch_material", material));
            }
        }
        class if class.starts_with("AecbDb") => {
            if let Some(length_of) = mep::length(document, handle) {
                props.push(length(&t!("Length"), "arch_length", length_of));
            }
            match Run::of(record).and_then(|run| run.section) {
                Some(Section::Circle { radius }) => props.push(length(&t!("Diameter"), "arch_diameter", 2.0 * radius)),
                Some(Section::Ring(corners)) => {
                    let size = |of: fn(&document::types::Vector2) -> f64| {
                        let (low, high) = corners
                            .iter()
                            .fold((f64::MAX, f64::MIN), |(low, high), (corner, _)| (low.min(of(corner)), high.max(of(corner))));
                        high - low
                    };
                    props.push(length(&t!("Width"), "arch_width", size(|corner| corner.x)));
                    props.push(length(&t!("Height"), "arch_height", size(|corner| corner.y)));
                }
                None => {}
            }
        }
        _ => {}
    }
    props
}
