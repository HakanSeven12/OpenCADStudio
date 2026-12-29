//! The title and the scale bar of a layout viewport (VIEWTITLE, SCALEBAR), and
//! the circle round what a detail viewport enlarges (VIEWDETAIL).
//!
//! All are ordinary block references with attributes, so any program shows
//! them. Extended data names the viewport each one follows. The bar's block is
//! one unit long: the reference's X scale gives its length and the attributes
//! carry its numbers, so a new viewport scale edits the reference alone and
//! never a block definition.

use document::entities::{
    AttributeDefinition, Circle, HorizontalAlignment, Insert, Line, LwPolyline, Solid,
};
use document::types::{Vector2, Vector3};
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};
use glam::DVec2;

/// The application the link to the viewport is kept under.
pub const APP: &str = "OCS_VIEW_MARK";
/// The application the name of a viewport is kept under, on the viewport.
pub const NAME_APP: &str = "OCS_VIEWPORT_NAME";

pub const TITLE_BLOCK: &str = "OCS_VIEW_TITLE";
pub const BAR_BLOCK: &str = "OCS_SCALE_BAR";
pub const DETAIL_BLOCK: &str = "OCS_DETAIL_MARK";

pub const TITLE_TAG: &str = "TITLE";
pub const SCALE_TAG: &str = "SCALE";
/// The letter beside the circle of a detail.
pub const DETAIL_TAG: &str = "DETAIL";
/// The numbers of the bar, from its start to its end.
pub const BAR_TAGS: [&str; 3] = ["START", "MIDDLE", "END"];

/// The printed length a new bar aims at, in millimetres.
pub const BAR_LENGTH_MM: f64 = 60.0;
/// The length of the line of the title block, in millimetres.
pub const TITLE_LENGTH_MM: f64 = 80.0;

/// Extended data holds 255 bytes in one string.
const NAME_BYTES: usize = 255;

const TITLE: &str = "TITLE";
const BAR: &str = "BAR";
const DETAIL: &str = "DETAIL";

/// The height of the letter of a detail, in millimetres.
pub const DETAIL_LETTER_MM: f64 = 5.0;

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
    /// The circle round the part of the model that `Mark::viewport` shows
    /// enlarged.
    Detail {
        /// The viewport on the same sheet that the circle lies on; `None` for
        /// a circle drawn in the model.
        parent: Option<Handle>,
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
            (DETAIL, []) => Kind::Detail { parent: None },
            (DETAIL, [XDataValue::Handle(parent), ..]) => Kind::Detail {
                parent: Some(*parent),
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
            Kind::Detail { parent } => {
                let mut values = vec![XDataValue::String(DETAIL.into()), viewport];
                values.extend(parent.map(XDataValue::Handle));
                values
            }
        }
    }

    /// Whether a change of `viewport` can change what the mark shows.
    pub fn follows(&self, viewport: impl Fn(&Handle) -> bool) -> bool {
        viewport(&self.viewport)
            || matches!(&self.kind, Kind::Detail { parent: Some(parent) } if viewport(parent))
    }

    /// Links the block reference `insert` to its viewport.
    pub fn write(&self, document: &mut Document, insert: Handle) {
        super::dispatch::set_entity_xdata(document, insert, APP, Some(self.values()));
    }
}

/// Points the copied titles and bars at the copies of their viewports. One
/// copied without its viewport keeps following the source's; with
/// `drop_unmapped` (a paste, whose source handles may name anything in this
/// drawing) it becomes a plain block. So does the circle of a detail that is
/// copied without the detail or without the viewport it lies on.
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
        // The circle of a detail needs both its viewports. Without one, the
        // link would pull the copy back onto the circle it was made from.
        let mut known = true;
        let circle = matches!(mark.kind, Kind::Detail { .. });
        if let Kind::Detail {
            parent: Some(parent),
        } = &mut mark.kind
        {
            match copies.get(parent) {
                Some(&copied) => *parent = copied,
                None => known = false,
            }
        }
        if let Some(&viewport) = copies.get(&mark.viewport).filter(|_| known) {
            mark.viewport = viewport;
            mark.write(document, copy);
        } else if drop_unmapped || circle {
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

/// A bar as it is to be drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// Its length on the sheet, in paper units.
    pub length: f64,
    /// The numbers at its start, middle and end.
    pub labels: [String; 3],
}

/// Distances whose half is a short number too.
const ROUND: [f64; 4] = [1.0, 2.0, 4.0, 6.0];

/// The round distance nearest to `value`, by ratio.
fn round_distance(value: f64) -> f64 {
    let decade = 10f64.powi(value.log10().floor() as i32);
    let far = |distance: &f64| (distance / value).ln().abs();
    ROUND
        .iter()
        .map(|round| round * decade)
        .chain([10.0 * decade])
        .min_by(|a, b| far(a).total_cmp(&far(b)))
        .unwrap_or(value)
}

fn number(value: f64) -> String {
    let text = format!("{value:.6}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The bar nearest to `target` paper units, where a paper unit shows
/// `ground` metres of the model.
pub fn read_bar(target: f64, ground: f64, units: Units) -> Option<Reading> {
    let metres = target * ground;
    if !metres.is_finite() || metres <= 0.0 || !ground.is_finite() || ground <= 0.0 {
        return None;
    }
    // The unit whose numbers stay short at this distance.
    let (unit, in_metres) = match units {
        Units::Metric if metres < 0.8 => ("mm", 0.001),
        Units::Metric if metres < 1600.0 => ("m", 1.0),
        Units::Metric => ("km", 1000.0),
        Units::Imperial if metres < 0.8 * 0.3048 => ("in", 0.0254),
        Units::Imperial => ("ft", 0.3048),
    };
    let distance = round_distance(metres / in_metres);
    let length = distance * in_metres / ground;
    (length.is_finite() && length > 0.0).then(|| Reading {
        length,
        labels: [
            "0".to_string(),
            number(distance / 2.0),
            format!("{} {unit}", number(distance)),
        ],
    })
}

fn attribute(tag: &str, prompt: &str, x: f64, y: f64, height: f64, centred: bool) -> EntityType {
    let mut definition =
        AttributeDefinition::new(tag.to_string(), prompt.to_string(), String::new());
    definition.set_position(Vector3::new(x, y, 0.0));
    definition.set_height(height);
    if centred {
        definition.horizontal_alignment = HorizontalAlignment::Center;
    }
    EntityType::AttributeDefinition(Box::new(definition))
}

/// The title: the name over a line, the scale under it. In millimetres.
pub fn title_block() -> Vec<EntityType> {
    vec![
        EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(TITLE_LENGTH_MM, 0.0, 0.0),
        )),
        attribute(TITLE_TAG, "View name", 0.0, 1.5, 5.0, false),
        attribute(SCALE_TAG, "View scale", 0.0, -4.5, 3.0, false),
    ]
}

/// The height of the bar, in millimetres.
const BAR_HEIGHT: f64 = 2.0;

/// The bar: four parts over a length of one, every other one filled. Its
/// heights are in millimetres.
pub fn bar_block() -> Vec<EntityType> {
    let mut outline = LwPolyline::new();
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, BAR_HEIGHT), (0.0, BAR_HEIGHT)] {
        outline.add_point(Vector2::new(x, y));
    }
    outline.is_closed = true;
    let filled = |from: f64| {
        let at = |x, y| Vector3::new(x, y, 0.0);
        // A SOLID's third and fourth corners cross over.
        EntityType::Solid(Box::new(Solid::new(
            at(from, 0.0),
            at(from + 0.25, 0.0),
            at(from, BAR_HEIGHT),
            at(from + 0.25, BAR_HEIGHT),
        )))
    };
    let mut entities = vec![EntityType::LwPolyline(outline), filled(0.0), filled(0.5)];
    for (n, tag) in BAR_TAGS.iter().enumerate() {
        entities.push(attribute(
            tag,
            tag,
            n as f64 * 0.5,
            BAR_HEIGHT + 1.0,
            2.5,
            true,
        ));
    }
    entities
}

/// The mark of a detail: a circle of radius one, which the reference's scale
/// makes as large as the detail's part of the model, and the detail's letter.
pub fn detail_block() -> Vec<EntityType> {
    let mut circle = Circle::new();
    circle.radius = 1.0;
    vec![
        EntityType::Circle(circle),
        attribute(DETAIL_TAG, "Detail", 0.0, 0.0, DETAIL_LETTER_MM, true),
    ]
}

/// Puts the circle `insert` round `centre` with `radius`. The letter keeps its
/// height and its place beside the circle, also where the user moved it.
pub fn place_circle(insert: &mut Insert, centre: DVec2, radius: f64) {
    let (old, base) = (insert.x_scale().abs(), insert.insert_point);
    if old <= f64::EPSILON {
        return;
    }
    let moved = |p: Vector3| {
        let away = DVec2::new(p.x - base.x, p.y - base.y);
        let at = centre + away + away.normalize_or_zero() * (radius - old);
        Vector3::new(at.x, at.y, p.z)
    };
    for attribute in &mut insert.attributes {
        let from = attribute.alignment_point;
        let at = moved(from);
        attribute.insertion_point.x += at.x - from.x;
        attribute.insertion_point.y += at.y - from.y;
        attribute.alignment_point = at;
    }
    insert.insert_point = Vector3::new(centre.x, centre.y, base.z);
    insert.set_x_scale(radius);
    insert.set_y_scale(radius);
    insert.set_z_scale(radius);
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

/// Gives the bar `insert` the length `length`. Its numbers go along the bar in
/// proportion, so one that the user moved keeps its place beside the bar.
pub fn stretch_bar(insert: &mut Insert, length: f64) {
    let old = insert.x_scale();
    if old.abs() <= f64::EPSILON || old == length {
        return;
    }
    let (sin, cos) = insert.rotation.sin_cos();
    let base = insert.insert_point;
    let grow = length / old - 1.0;
    let moved = |p: Vector3| {
        let along = ((p.x - base.x) * cos + (p.y - base.y) * sin) * grow;
        Vector3::new(p.x + along * cos, p.y + along * sin, p.z)
    };
    for attribute in &mut insert.attributes {
        attribute.insertion_point = moved(attribute.insertion_point);
        attribute.alignment_point = moved(attribute.alignment_point);
    }
    insert.set_x_scale(length);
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
