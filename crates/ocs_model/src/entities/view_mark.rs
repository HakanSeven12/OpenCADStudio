//! The title and the scale bar of a layout viewport (VIEWTITLE, SCALEBAR).
//!
//! Both are ordinary block references with attributes, so any program shows
//! them. Extended data names the viewport each one follows. A new viewport
//! scale edits the reference alone and never a block definition.

use document::entities::{AttributeDefinition, Insert, Line};
use document::types::Vector3;
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};

/// The application the link to the viewport is kept under.
pub const APP: &str = "OCS_VIEW_MARK";
/// The application the name of a viewport is kept under, on the viewport.
pub const NAME_APP: &str = "OCS_VIEWPORT_NAME";

pub const TITLE_BLOCK: &str = "OCS_VIEW_TITLE";

pub const TITLE_TAG: &str = "TITLE";
pub const SCALE_TAG: &str = "SCALE";
/// The length of the line of the title block, in millimetres.
pub const TITLE_LENGTH_MM: f64 = 80.0;

/// Extended data holds 255 bytes in one string.
const NAME_BYTES: usize = 255;

const TITLE: &str = "TITLE";
const BAR: &str = "BAR";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units {
    Metric,
    Imperial,
}

impl Units {
    pub fn key(self) -> &'static str {
        match self {
            Self::Metric => "M",
            Self::Imperial => "FT",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Metric, Self::Imperial]
            .into_iter()
            .find(|units| units.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Title,
    Bar {
        units: Units,
        /// The length the bar aims at, in paper units. The round distances
        /// leave the bar near it; kept, so that a run of zooms does not drift.
        target: f64,
        /// The length the bar was last given. Another one now means that the
        /// user scaled the bar.
        length: f64,
    },
}

/// What a title or a scale bar follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub viewport: Handle,
    pub kind: Kind,
}

impl Mark {
    pub fn of(insert: &Insert) -> Option<Self> {
        let record = insert.common.extended_data.get_record(APP)?;
        let [XDataValue::String(kind), XDataValue::Handle(viewport), rest @ ..] =
            record.values.as_slice()
        else {
            return None;
        };
        let kind = match (kind.as_str(), rest) {
            (TITLE, _) => Kind::Title,
            (
                BAR,
                [XDataValue::String(units), XDataValue::Real(target), XDataValue::Real(length), ..],
            ) => Kind::Bar {
                units: Units::from_key(units)?,
                target: *target,
                length: *length,
            },
            _ => return None,
        };
        Some(Self {
            viewport: *viewport,
            kind,
        })
    }

    pub fn values(&self) -> Vec<XDataValue> {
        let viewport = XDataValue::Handle(self.viewport);
        match self.kind {
            Kind::Title => vec![XDataValue::String(TITLE.into()), viewport],
            Kind::Bar {
                units,
                target,
                length,
            } => vec![
                XDataValue::String(BAR.into()),
                viewport,
                XDataValue::String(units.key().into()),
                XDataValue::Real(target),
                XDataValue::Real(length),
            ],
        }
    }

    /// Links the block reference `insert` to its viewport.
    pub fn write(&self, document: &mut Document, insert: Handle) {
        super::dispatch::set_entity_xdata(document, insert, APP, Some(self.values()));
    }
}

/// Points the copied titles and bars at the copies of their viewports. One
/// copied without its viewport keeps following the source's; with
/// `drop_unmapped` (a paste, whose source handles may name anything in this
/// drawing) it becomes a plain block.
pub fn remap_copies(
    document: &mut Document,
    copies: &rustc_hash::FxHashMap<Handle, Handle>,
    drop_unmapped: bool,
) {
    for &copy in copies.values() {
        let Some(EntityType::Insert(insert)) = document.get_entity(copy) else {
            continue;
        };
        let Some(mut mark) = Mark::of(insert) else {
            continue;
        };
        if let Some(&viewport) = copies.get(&mark.viewport) {
            mark.viewport = viewport;
            mark.write(document, copy);
        } else if drop_unmapped {
            super::dispatch::set_entity_xdata(document, copy, APP, None);
        }
    }
}

/// The name of a viewport; empty without one.
pub fn viewport_name(document: &Document, viewport: Handle) -> String {
    let record = document
        .get_entity(viewport)
        .and_then(|entity| entity.common().extended_data.get_record(NAME_APP));
    match record.and_then(|record| record.values.first()) {
        Some(XDataValue::String(name)) => name.clone(),
        _ => String::new(),
    }
}

/// `name` as a viewport can keep it.
pub fn clean_name(name: &str) -> &str {
    let name = name.trim();
    let mut end = name.len().min(NAME_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name.get(..end).unwrap_or_default().trim_end()
}

pub fn set_viewport_name(document: &mut Document, viewport: Handle, name: &str) {
    let name = clean_name(name);
    let values = (!name.is_empty()).then(|| vec![XDataValue::String(name.into())]);
    super::dispatch::set_entity_xdata(document, viewport, NAME_APP, values);
}

fn attribute(tag: &str, prompt: &str, x: f64, y: f64, height: f64) -> EntityType {
    let mut definition =
        AttributeDefinition::new(tag.to_string(), prompt.to_string(), String::new());
    definition.set_position(Vector3::new(x, y, 0.0));
    definition.set_height(height);
    EntityType::AttributeDefinition(definition)
}

/// The title: the name over a line, the scale under it. In millimetres.
pub fn title_block() -> Vec<EntityType> {
    vec![
        EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(TITLE_LENGTH_MM, 0.0, 0.0),
        )),
        attribute(TITLE_TAG, "View name", 0.0, 1.5, 5.0),
        attribute(SCALE_TAG, "View scale", 0.0, -4.5, 3.0),
    ]
}

/// Whether the block `name` has an attribute for each of `tags`. A block of
/// that name which a user changed is still used while it has.
pub fn has_tags(document: &Document, name: &str, tags: &[&str]) -> bool {
    tags.iter().all(|tag| {
        document.entities_in_block(name).any(
            |entity| matches!(entity, EntityType::AttributeDefinition(d) if d.tag.eq_ignore_ascii_case(tag)),
        )
    })
}

/// Sets the attribute `tag` to `value`.
pub fn set_attribute(insert: &mut Insert, tag: &str, value: &str) {
    for attribute in &mut insert.attributes {
        if attribute.tag.eq_ignore_ascii_case(tag) && attribute.value != value {
            attribute.set_value(value);
        }
    }
}

pub fn attribute_value<'a>(insert: &'a Insert, tag: &str) -> Option<&'a str> {
    let found = insert
        .attributes
        .iter()
        .find(|attribute| attribute.tag.eq_ignore_ascii_case(tag));
    found.map(|attribute| attribute.value.as_str())
}

#[cfg(test)]
#[path = "view_mark_tests.rs"]
mod tests;
