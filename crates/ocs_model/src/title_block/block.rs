//! The block a design makes, and what can be read back from it.
//!
//! The border holds the design in its extended data, so the design goes with
//! the block to a library, to another drawing and through a save.

use document::entities::{
    AttributeDefinition, BoundaryEdge, BoundaryPath, EntityCommon, Hatch, HorizontalAlignment,
    Line, LwPolyline, PolylineEdge, Text, TextHorizontalAlignment,
};
use document::types::{Color, LineWeight, Vector2, Vector3};
use document::xdata::{ExtendedDataRecord, XDataValue};
use document::{Document, EntityType, Handle};
use glam::DVec3;

use super::layout::{layout, Label, Layout, Rect};
use super::store::{self, StoreError};
use super::{Align, Design, Source};
use crate::catalog::paper_catalog::PaperUnits;
use crate::entities::{dispatch, field, text_start, transform::EntityTransform};

/// The application of the extended data.
pub const APP: &str = "OCS_TITLEBLOCK";
/// The layer of a title block and of all in it.
pub const LAYER: &str = "TITLEBLOCK";
const DESIGN: &str = "DESIGN";
const LOGO: &str = "LOGO";

/// A picture or shapes for the cell of the logo, from the origin to `size`.
#[derive(Clone, Debug, PartialEq)]
pub struct Logo {
    pub entities: Vec<EntityType>,
    pub size: (f64, f64),
}

/// A shape of a logo that is made of lines: closed outlines to fill, or runs
/// to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub outlines: Vec<Vec<(f64, f64)>>,
    pub fill: Option<[u8; 3]>,
    /// The colour and the width of its line, and whether it closes.
    pub stroke: Option<([u8; 3], f64, bool)>,
}

/// The largest rectangle with the proportions of `size` in the middle of
/// `room`.
pub fn fit((w, h): (f64, f64), room: Rect) -> Rect {
    let scale = (room.w / w).min(room.h / h);
    let (w, h) = (w * scale, h * scale);
    Rect {
        x: room.x + (room.w - w) / 2.0,
        y: room.y + (room.h - h) / 2.0,
        w,
        h,
    }
}

fn colour([r, g, b]: [u8; 3]) -> Color {
    // Black is a line in the colour of the drawing: it shows on a dark screen
    // and prints black.
    if [r, g, b] == [0; 3] {
        Color::Index(7)
    } else {
        Color::Rgb { r, g, b }
    }
}

impl Logo {
    pub fn from_shapes(shapes: &[Shape], size: (f64, f64)) -> Self {
        let mut entities = Vec::new();
        for shape in shapes {
            if let Some(fill) = shape.fill {
                let mut hatch = Hatch::solid();
                hatch.common.color = colour(fill);
                hatch.paths = shape
                    .outlines
                    .iter()
                    .map(|outline| {
                        let points = outline.iter().map(|(x, y)| Vector2::new(*x, *y)).collect();
                        let mut path = BoundaryPath::new();
                        // `add_edge` sets the flag that a file needs for a polyline.
                        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(points, true)));
                        path
                    })
                    .collect();
                entities.push(EntityType::Hatch(Box::new(hatch)));
            }
            if let Some((stroke, width, closed)) = shape.stroke {
                for outline in &shape.outlines {
                    let points = outline.iter().map(|(x, y)| Vector2::new(*x, *y)).collect();
                    let mut line = LwPolyline::from_points(points);
                    line.is_closed = closed;
                    line.constant_width = width;
                    line.common.color = colour(stroke);
                    entities.push(EntityType::LwPolyline(line));
                }
            }
        }
        Self { entities, size }
    }

    fn moved(&self, from: Rect, to: Rect) -> Vec<EntityType> {
        let steps = [
            EntityTransform::Translate(DVec3::new(-from.x, -from.y, 0.0)),
            EntityTransform::Scale {
                center: DVec3::ZERO,
                factor: to.w / from.w,
            },
            EntityTransform::Translate(DVec3::new(to.x, to.y, 0.0)),
        ];
        let mut entities = self.entities.clone();
        for entity in &mut entities {
            for step in &steps {
                dispatch::apply_transform(entity, step);
            }
        }
        entities
    }

    /// The logo in the middle of `room`, marked with its rectangle.
    fn placed(&self, room: Rect) -> Vec<EntityType> {
        let from = Rect {
            x: 0.0,
            y: 0.0,
            w: self.size.0,
            h: self.size.1,
        };
        let to = fit(self.size, room);
        let mut entities = self.moved(from, to);
        for entity in &mut entities {
            let mut values = vec![XDataValue::String(LOGO.to_string())];
            values.extend([to.x, to.y, to.w, to.h].map(XDataValue::Real));
            mark(entity.common_mut(), values);
        }
        entities
    }
}

fn mark(common: &mut EntityCommon, values: Vec<XDataValue>) {
    let mut record = ExtendedDataRecord::new(APP);
    for value in values {
        record.add_value(value);
    }
    common.extended_data = document::xdata::ExtendedData::new();
    common.extended_data.add_record(record);
}

/// The values of the mark of `entity` after its first one, `kind`.
fn marked<'a>(entity: &'a EntityType, kind: &str) -> Option<&'a [XDataValue]> {
    let record = entity
        .common()
        .extended_data
        .records()
        .iter()
        .find(|record| record.application_name == APP)?;
    match record.values.split_first()? {
        (XDataValue::String(own), rest) if own == kind => Some(rest),
        _ => None,
    }
}

fn point((x, y): (f64, f64)) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn definition(label: &Label, tag: &str, prompt: &str, typed: bool, style: &str) -> EntityType {
    let mut own = AttributeDefinition::new(tag.into(), prompt.into(), label.text.clone());
    own.insertion_point = point(label.at);
    own.alignment_point = point(label.at);
    own.height = label.height;
    own.horizontal_alignment = match label.align {
        Align::Left => HorizontalAlignment::Left,
        Align::Center => HorizontalAlignment::Center,
        Align::Right => HorizontalAlignment::Right,
    };
    own.text_style = style.to_string();
    // INSERT asks for what a person types only.
    own.flags.preset = !typed;
    own.flags.locked_position = true;
    own.lock_position = true;
    EntityType::AttributeDefinition(own)
}

/// The text style of `design` that `document` has.
fn text_style(document: &Document, design: &Design) -> String {
    if document.text_styles.contains(&design.text_style) {
        design.text_style.clone()
    } else {
        "Standard".to_string()
    }
}

/// The objects of the block of `design`, with the lower left corner of the
/// paper at the origin.
pub fn entities(
    document: &Document,
    design: &Design,
    layout: &Layout,
    logo: Option<&Logo>,
) -> Result<Vec<EntityType>, StoreError> {
    let style = text_style(document, design);
    let border = layout.border;
    let mut frame = LwPolyline::from_points(vec![
        Vector2::new(border.x, border.y),
        Vector2::new(border.right(), border.y),
        Vector2::new(border.right(), border.top()),
        Vector2::new(border.x, border.top()),
    ]);
    frame.is_closed = true;
    frame.common.line_weight = LineWeight::from_value(design.sheet.weight);
    let mut values = vec![XDataValue::String(DESIGN.to_string())];
    values.extend(
        store::to_pieces(design)?
            .into_iter()
            .map(XDataValue::String),
    );
    mark(&mut frame.common, values);
    let mut entities = vec![EntityType::LwPolyline(frame)];
    if let (Some(logo), Some(room)) = (logo, layout.logo) {
        entities.extend(logo.placed(room));
    }
    entities.extend(
        layout
            .lines
            .iter()
            .map(|[a, b]| EntityType::Line(Line::from_points(point(*a), point(*b)))),
    );
    entities.extend(layout.texts.iter().map(|label| {
        let mut text = Text::new();
        text.value.clone_from(&label.text);
        text.insertion_point = point(label.at);
        text.height = label.height;
        text.style.clone_from(&style);
        if label.align != Align::Left {
            text.alignment_point = Some(point(label.at));
        }
        text.horizontal_alignment = match label.align {
            Align::Left => TextHorizontalAlignment::Left,
            Align::Center => TextHorizontalAlignment::Center,
            Align::Right => TextHorizontalAlignment::Right,
        };
        EntityType::Text(text)
    }));
    entities.extend(layout.values.iter().map(|value| {
        let typed = value.source.is_typed() && !value.revision;
        definition(&value.label, &value.tag, &value.prompt, typed, &style)
    }));
    for entity in &mut entities {
        entity.common_mut().layer = LAYER.to_string();
        text_start::follow_edit(document, None, entity);
    }
    Ok(entities)
}

/// The insertion units of a block of `design`.
pub fn units(design: &Design) -> i16 {
    match design.sheet.units {
        PaperUnits::Millimeters => 4,
        PaperUnits::Inches => 1,
    }
}

/// The definitions of `block` by tag.
fn definitions(document: &Document, block: &str) -> Vec<(String, Handle)> {
    document
        .entities_in_block(block)
        .filter_map(|entity| match entity {
            EntityType::AttributeDefinition(own) => Some((own.tag.clone(), own.common.handle)),
            _ => None,
        })
        .collect()
}

/// Takes the fields off the definitions of `block`, before they go.
pub fn remove_fields(document: &mut Document, block: &str) {
    for (_, handle) in definitions(document, block) {
        document.remove_text_field(handle);
    }
}

/// What the block needs beside its objects: its units, the custom properties
/// it reads and the fields that read them. A property the drawing has keeps
/// its value.
pub fn finish(document: &mut Document, block: &str, design: &Design, layout: &Layout) {
    if !document.app_ids.contains(APP) {
        let mut app = document::tables::AppId::new(APP);
        app.handle = document.allocate_handle();
        let _ = document.app_ids.add(app);
    }
    if let Some(record) = document.block_records.get_mut(block) {
        record.units = units(design);
    }
    for property in design.properties() {
        let own = &mut document.summary_info.custom_properties;
        match own.iter_mut().find(|(name, _)| same(name, property)) {
            // A field does not find a name with spaces around it.
            Some((name, _)) if name.trim() != name => *name = name.trim().to_string(),
            Some(_) => {}
            None => own.push((property.trim().to_string(), String::new())),
        }
    }
    let definitions = definitions(document, block);
    let mut hosts = Vec::new();
    for value in &layout.values {
        // A field wants the name as the drawing spells it.
        let properties = &document.summary_info.custom_properties;
        let source = match &value.source {
            Source::Shared(own) => properties
                .iter()
                .find(|(name, _)| same(name, own))
                .map_or(value.source.clone(), |(name, _)| {
                    Source::Shared(name.clone())
                }),
            other => other.clone(),
        };
        let Some(code) = source.code() else {
            continue;
        };
        if let Some((_, handle)) = definitions.iter().find(|(tag, _)| *tag == value.tag) {
            field::set_text_field(document, *handle, Some((code, Vec::new())), "----");
            hosts.push(*handle);
        }
    }
    field::update_fields(document, 32, Some(&hosts));
}

/// Whether two names of a custom property are the same one.
pub fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Whether two names are those of one block, as the table of blocks sees it.
pub fn same_block(a: &str, b: &str) -> bool {
    document::tables::normalize_name(a) == document::tables::normalize_name(b)
}

/// The value of the custom property `name`.
pub fn property<'a>(document: &'a Document, name: &str) -> &'a str {
    document
        .summary_info
        .custom_properties
        .iter()
        .find(|(own, _)| same(own, name))
        .map_or("", |(_, value)| value)
}

/// Gives the custom property `name` a value.
pub fn set_property(document: &mut Document, name: &str, value: &str) {
    let own = &mut document.summary_info.custom_properties;
    match own.iter_mut().find(|(own, _)| same(own, name)) {
        Some((_, old)) => *old = value.to_string(),
        None => own.push((name.trim().to_string(), value.to_string())),
    }
}

/// The design in `entities`, which are those of a block or of a library file.
pub fn design_of<'a>(
    entities: impl IntoIterator<Item = &'a EntityType>,
) -> Option<Result<Design, StoreError>> {
    entities.into_iter().find_map(|entity| {
        let values = marked(entity, DESIGN)?;
        let pieces: Vec<&str> = values
            .iter()
            .filter_map(|value| match value {
                XDataValue::String(piece) => Some(piece.as_str()),
                _ => None,
            })
            .collect();
        Some(store::from_pieces(&pieces))
    })
}

/// The logo in `entities`.
pub fn logo_of<'a>(entities: impl IntoIterator<Item = &'a EntityType>) -> Option<Logo> {
    let mut found: Option<(Rect, Vec<EntityType>)> = None;
    for entity in entities {
        let Some(values) = marked(entity, LOGO) else {
            continue;
        };
        let reals: Vec<f64> = values
            .iter()
            .filter_map(|value| match value {
                XDataValue::Real(real) => Some(*real),
                _ => None,
            })
            .collect();
        let Ok([x, y, w, h]) = <[f64; 4]>::try_from(reals) else {
            continue;
        };
        if !(w > 0.0 && h > 0.0) {
            continue;
        }
        let mut entity = entity.clone();
        let common = entity.common_mut();
        common.handle = Handle::NULL;
        common.owner_handle = Handle::NULL;
        common.extended_data = document::xdata::ExtendedData::new();
        found
            .get_or_insert_with(|| (Rect { x, y, w, h }, Vec::new()))
            .1
            .push(entity);
    }
    let (from, entities) = found?;
    let size = (from.w, from.h);
    let logo = Logo { entities, size };
    let entities = logo.moved(
        from,
        Rect {
            x: 0.0,
            y: 0.0,
            ..from
        },
    );
    Some(Logo { entities, size })
}

/// The title blocks of the drawing by name, with their designs.
pub fn designs(document: &Document) -> Vec<(String, Result<Design, StoreError>)> {
    let mut found: Vec<_> = document
        .block_records
        .iter()
        // A layout is a block too, and so is one of an external reference.
        .filter(|record| !record.name.starts_with('*') && !record.name.contains('|'))
        .filter_map(|record| {
            let design = design_of(document.entities_in_block(&record.name))?;
            Some((record.name.clone(), design))
        })
        .collect();
    found.sort_by_cached_key(|(name, _)| name.to_lowercase());
    found
}

/// Whether someone changed the block by hand since `design` made it, so that
/// making it again loses that.
pub fn edited_by_hand(document: &Document, block: &str, design: &Design) -> bool {
    /// What a person can see of an object of the block.
    fn seen(entity: &EntityType) -> Option<String> {
        let at = |p: Vector3| format!("{:.3} {:.3}", p.x, p.y);
        Some(match entity {
            EntityType::Line(line) => format!("line {} {}", at(line.start), at(line.end)),
            EntityType::Text(text) => {
                format!(
                    "text {} {} {:.3}",
                    text.value,
                    at(text.insertion_point),
                    text.height
                )
            }
            EntityType::AttributeDefinition(own) => {
                format!(
                    "value {} {} {:.3}",
                    own.tag,
                    at(own.insertion_point),
                    own.height
                )
            }
            EntityType::LwPolyline(own) if marked(entity, DESIGN).is_some() => {
                let corners = own
                    .vertices
                    .iter()
                    .map(|v| at(Vector3::new(v.location.x, v.location.y, 0.0)));
                format!("border {}", corners.collect::<Vec<_>>().join(" "))
            }
            EntityType::Block(_) | EntityType::BlockEnd(_) => return None,
            _ if marked(entity, LOGO).is_some() => return None,
            _ => "other".to_string(),
        })
    }
    let Ok(layout) = layout(design) else {
        return true;
    };
    let Ok(made) = entities(document, design, &layout, None) else {
        return true;
    };
    let mut made: Vec<String> = made.iter().filter_map(seen).collect();
    let mut present: Vec<String> = document.entities_in_block(block).filter_map(seen).collect();
    made.sort_unstable();
    present.sort_unstable();
    made != present
}
