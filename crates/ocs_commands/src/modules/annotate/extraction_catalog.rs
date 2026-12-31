//! What the data extraction wizard can extract: the object name and type each
//! drawing object is listed under, and the properties (with their display
//! names and categories) and formatted values it offers for it.

use document::types::Color;
use crate::entities::property_sets;
use document::{Document, EntityType};

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// One extractable property: its key, display name and category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Property {
    pub key: &'static str,
    pub name: &'static str,
    pub category: &'static str,
}

fn leaked(tag: &str) -> &'static str {
    static KEYS: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let mut keys = KEYS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(found) = keys.get(tag) {
        return found;
    }
    let leaked: &'static str = Box::leak(tag.to_string().into_boxed_str());
    keys.insert(leaked.to_string(), leaked);
    leaked
}

/// The prefix of a per-attribute property key.
///
/// The `Attribute.` prefix is ours; the rest is the upper-cased tag so the
/// key never shadows a built-in one.
pub const ATTRIBUTE_PREFIX: &str = "Attribute.";
/// The value of a property set: `PropertySet.<set>.<property>`.
pub const PROPERTY_SET_PREFIX: &str = "PropertySet.";

/// The properties for an object's block attributes: one per tag the block
/// declares, whether the value is placed on this instance or falls back to
/// the definition's default for constant attributes.
fn insert_attribute_properties(doc: &Document, insert: &document::entities::Insert) -> Vec<Property> {
    doc.block_records
        .get(&insert.block_name)
        .map(|record| {
            let mut seen = std::collections::HashSet::new();
            record
                .entity_handles
                .iter()
                .filter_map(|handle| doc.get_entity(*handle))
                .filter_map(|entity| match entity {
                    EntityType::AttributeDefinition(definition) => Some(definition.clone()),
                    _ => None,
                })
                .filter(|definition| {
                    // Keep the first definition for a repeated tag.
                    seen.insert(definition.tag.to_uppercase())
                })
                .map(|definition| {
                    let tag = definition.tag.to_uppercase();
                    Property {
                        key: leaked(&format!("{ATTRIBUTE_PREFIX}{tag}")),
                        name: leaked(&tag),
                        category: ATTRIBUTES,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The dynamic-block rows of a reference, shared by every extraction of
/// dynamic content: each is `(key, label, value)` with the upper-cased
/// parameter label as the key.
fn dynamic_rows(doc: &Document, insert: &document::entities::Insert) -> Vec<(String, String, String)> {
    use crate::scene::model::object::PropValue;
    let mut rows = Vec::new();
    for row in crate::scene::block_parameter_properties::properties(
        doc,
        None,
        0,
        insert.common.handle,
    ) {
        let value = match row.value {
            PropValue::BlockNumber { value, .. } => value,
            PropValue::BlockChoice { selected, options, .. } => {
                options.get(selected).cloned().unwrap_or_default()
            }
            _ => continue,
        };
        let label = row.label.clone();
        rows.push((format!("Parameter.{}", label.to_uppercase()), label, value));
    }
    for row in crate::scene::block_lookup::reference_properties(
        doc,
        None,
        0,
        insert.common.handle,
    ) {
        let value = match row.value {
            PropValue::BlockChoice { selected, options, .. } => {
                options.get(selected).cloned().unwrap_or_default()
            }
            PropValue::ReadOnlyWithTooltip { value, .. } => value,
            _ => continue,
        };
        let label = row.label.clone();
        rows.push((format!("Lookup.{}", label.to_uppercase()), label, value));
    }
    rows
}

/// The dynamic-block parameter and lookup properties of a reference, shared
/// by every extraction of dynamic content.
fn dynamic_properties(doc: &Document, insert: &document::entities::Insert) -> Vec<Property> {
    let mut seen = std::collections::HashSet::new();
    let mut list = Vec::new();
    for (key, label, _) in dynamic_rows(doc, insert) {
        if !seen.insert(key.clone()) {
            continue;
        }
        list.push(Property {
            key: leaked(&key),
            name: leaked(&label),
            category: DYNAMICS,
        });
    }
    list
}

/// The block-attribute values of an object, keyed by upper-cased tag.
fn insert_attribute_values(
    doc: &Document,
    insert: &document::entities::Insert,
) -> HashMap<String, String> {
    let mut values = HashMap::new();
    if let Some(record) = doc.block_records.get(&insert.block_name) {
        for handle in &record.entity_handles {
            if let Some(EntityType::AttributeDefinition(definition)) = doc.get_entity(*handle) {
                let tag = definition.tag.to_uppercase();
                if values.contains_key(&tag) {
                    continue;
                }
                let value = if let Some(placed) = insert
                    .attributes
                    .iter()
                    .find(|attribute| attribute.tag.eq_ignore_ascii_case(&tag))
                {
                    placed.value.clone()
                } else if definition.flags.constant {
                    definition.default_value.clone()
                } else {
                    String::new()
                };
                values.insert(tag, value);
            }
        }
    }
    for attribute in &insert.attributes {
        // An instance can carry a value for a tag whose definition has been
        // removed; surface it rather than dropping it silently.
        values
            .entry(attribute.tag.to_uppercase())
            .or_insert_with(|| attribute.value.clone());
    }
    values
}

const fn p(key: &'static str, name: &'static str, category: &'static str) -> Property {
    Property {
        key,
        name,
        category,
    }
}

const GENERAL: &str = "General";
const ATTRIBUTES: &str = "Attributes";
const DYNAMICS: &str = "Dynamics";
const GEOMETRY: &str = "Geometry";
const DRAWING: &str = "Drawing";
const TEXT: &str = "Text";
const VISUALIZATION: &str = "3D Visualization";
const MISC: &str = "Misc";

/// The drawing-level properties every object offers.
const DRAWING_PROPERTIES: [Property; 15] = [
    p("AcDxDwgSummaryDwgAuthor", "Author", DRAWING),
    p("AcDxDwgSummaryDwgComments", "Comments", DRAWING),
    p(
        "AcDxDwgSummaryDwgRevisionNumber",
        "Drawing Revision Number",
        DRAWING,
    ),
    p("AcDxDwgSummaryDwgAccessed", "File Accessed", DRAWING),
    p("AcDxDwgSummaryDwgCreated", "File Created", DRAWING),
    p(
        "AcDxDwgSummaryDwgLastSavedBy",
        "File Last Saved By",
        DRAWING,
    ),
    p("AcDxDwgSummaryDwgLocation", "File Location", DRAWING),
    p("AcDxDwgSummaryDwgModified", "File Modified", DRAWING),
    p("AcDxDwgSummaryDwgName", "File Name", DRAWING),
    p("AcDxDwgSummaryDwgSize", "File Size", DRAWING),
    p("AcDxDwgSummaryDwgHyperLinkBase", "Hyperlink Base", DRAWING),
    p("AcDxDwgSummaryDwgKeywords", "Keywords", DRAWING),
    p("AcDxDwgSummaryDwgSubject", "Subject", DRAWING),
    p("AcDxDwgSummaryDwgTitle", "Title", DRAWING),
    p(
        "AcDxDwgSummaryDwgTotalEditingTime",
        "Total Editing Time",
        DRAWING,
    ),
];

const ENTITY_PROPERTIES: [Property; 10] = [
    p("Color", "Color", GENERAL),
    p("AcDxEntityHyperlink", "Hyperlink", GENERAL),
    p("Layer", "Layer", GENERAL),
    p("Linetype", "Linetype", GENERAL),
    p("LinetypeScale", "Linetype Scale", GENERAL),
    p("LineWeight", "Lineweight", GENERAL),
    p("PlotStyleName", "Plot Style", GENERAL),
    p("EdgeStyleId", "EdgeStyleId", VISUALIZATION),
    p("FaceStyleId", "FaceStyleId", VISUALIZATION),
    p("VisualStyleId", "VisualStyleId", VISUALIZATION),
];

const THICKNESS: Property = p("Thickness", "Thickness", GENERAL);
const MATERIAL: Property = p("Material", "Material", VISUALIZATION);

const LINE: [Property; 11] = [
    p("Angle", "Angle", GEOMETRY),
    p("Delta.X", "Delta X", GEOMETRY),
    p("Delta.Y", "Delta Y", GEOMETRY),
    p("Delta.Z", "Delta Z", GEOMETRY),
    p("EndPoint.X", "End X", GEOMETRY),
    p("EndPoint.Y", "End Y", GEOMETRY),
    p("EndPoint.Z", "End Z", GEOMETRY),
    p("Length", "Length", GEOMETRY),
    p("StartPoint.X", "Start X", GEOMETRY),
    p("StartPoint.Y", "Start Y", GEOMETRY),
    p("StartPoint.Z", "Start Z", GEOMETRY),
];

const CIRCLE: [Property; 7] = [
    p("Area", "Area", GEOMETRY),
    p("Center.X", "Center X", GEOMETRY),
    p("Center.Y", "Center Y", GEOMETRY),
    p("Center.Z", "Center Z", GEOMETRY),
    p("Circumference", "Circumference", GEOMETRY),
    p("Diameter", "Diameter", GEOMETRY),
    p("Radius", "Radius", GEOMETRY),
];

const ARC: [Property; 9] = [
    p("ArcLength", "Arc Length", GEOMETRY),
    p("Area", "Area", GEOMETRY),
    p("Center.X", "Center X", GEOMETRY),
    p("Center.Y", "Center Y", GEOMETRY),
    p("Center.Z", "Center Z", GEOMETRY),
    p("EndAngle", "End Angle", GEOMETRY),
    p("Radius", "Radius", GEOMETRY),
    p("StartAngle", "Start Angle", GEOMETRY),
    p("TotalAngle", "Total Angle", GEOMETRY),
];

const TEXT_GEOMETRY: [Property; 3] = [
    p("Position.X", "Position X", GEOMETRY),
    p("Position.Y", "Position Y", GEOMETRY),
    p("Position.Z", "Position Z", GEOMETRY),
];

const SINGLE_LINE_TEXT: [Property; 6] = [
    p("Height", "Height", TEXT),
    p("Oblique", "Obliquing", TEXT),
    p("Rotation", "Rotation", TEXT),
    p("TextStyleName", "Style", TEXT),
    p("TextString", "Value", TEXT),
    p("WidthFactor", "Width Factor", TEXT),
];

const MULTILINE_TEXT: [Property; 4] = [
    p("Height", "Height", TEXT),
    p("Rotation", "Rotation", TEXT),
    p("TextStyleName", "Style", TEXT),
    p("TextString", "Value", TEXT),
];

const POLYLINE: [Property; 4] = [
    p("Area", "Area", GEOMETRY),
    p("Closed", "Closed", MISC),
    p("Elevation", "Elevation", GEOMETRY),
    p("Length", "Length", GEOMETRY),
];

const BLOCK: [Property; 7] = [
    p("Position.X", "Position X", GEOMETRY),
    p("Position.Y", "Position Y", GEOMETRY),
    p("Position.Z", "Position Z", GEOMETRY),
    p("Rotation", "Rotation", GEOMETRY),
    p("ScaleFactors.X", "Scale X", GEOMETRY),
    p("ScaleFactors.Y", "Scale Y", GEOMETRY),
    p("ScaleFactors.Z", "Scale Z", GEOMETRY),
];

/// The name an object is listed and extracted under, and whether it is a
/// block reference (listed by block name).
pub fn object_name(entity: &EntityType) -> (String, bool) {
    let name = match entity {
        EntityType::Insert(insert) => return (insert.block_name.clone(), true),
        EntityType::Line(_) => "Line",
        EntityType::Circle(_) => "Circle",
        EntityType::Arc(_) => "Arc",
        EntityType::Text(_) => "Text",
        EntityType::MText(_) => "MText",
        EntityType::LwPolyline(_) => "Polyline",
        EntityType::Point(_) => "Point",
        EntityType::Ellipse(_) => "Ellipse",
        EntityType::Spline(_) => "Spline",
        EntityType::Hatch(_) => "Hatch",
        EntityType::Table(_) => "Table",
        EntityType::Solid(_) => "2D Solid",
        EntityType::MultiLeader(_) => "Multileader",
        _ => {
            let dxf = crate::entities::names::dxf_name(entity);
            let mut name = dxf.to_ascii_lowercase();
            if let Some(first) = name.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            return (name, false);
        }
    };
    (name.to_string(), false)
}

/// The properties an object offers, in no particular order.
pub fn properties(entity: &EntityType, doc: &Document) -> Vec<Property> {
    let mut list: Vec<Property> = ENTITY_PROPERTIES.to_vec();
    list.extend(DRAWING_PROPERTIES);
    match entity {
        EntityType::Line(_) => list.extend_from_slice(&LINE),
        EntityType::Circle(_) => list.extend_from_slice(&CIRCLE),
        EntityType::Arc(_) => list.extend_from_slice(&ARC),
        EntityType::Text(_) => list.extend_from_slice(&SINGLE_LINE_TEXT),
        EntityType::MText(_) => list.extend_from_slice(&MULTILINE_TEXT),
        EntityType::LwPolyline(_) => list.extend_from_slice(&POLYLINE),
        EntityType::Insert(insert) => {
            list.extend_from_slice(&BLOCK);
            list.extend(insert_attribute_properties(doc, insert));
            list.extend(dynamic_properties(doc, insert));
        }
        _ => {}
    }
    if matches!(entity, EntityType::Text(_) | EntityType::MText(_)) {
        list.extend(TEXT_GEOMETRY);
    }
    if matches!(
        entity,
        EntityType::Line(_)
            | EntityType::Circle(_)
            | EntityType::Arc(_)
            | EntityType::Text(_)
            | EntityType::LwPolyline(_)
            | EntityType::Point(_)
    ) {
        list.push(THICKNESS);
    }
    if !matches!(entity, EntityType::Text(_) | EntityType::MText(_)) {
        list.push(MATERIAL);
    }
    for (definition, _) in property_sets::attached(doc, entity.common().handle) {
        list.extend(definition.properties.iter().filter(|property| !property.automatic).map(|property| Property {
            key: leaked(&format!("{PROPERTY_SET_PREFIX}{}.{}", definition.name, property.name)),
            name: leaked(&property.name),
            category: leaked(&definition.name),
        }));
    }
    list
}

/// Drawing-wide values: file facts and the summary information.
pub struct DrawingFacts {
    pub location: String,
    pub file_name: String,
    pub size: String,
    pub created: String,
    pub modified: String,
    pub accessed: String,
    pub editing_time: String,
    pub author: String,
    pub comments: String,
    pub revision: String,
    pub last_saved_by: String,
    pub hyperlink_base: String,
    pub keywords: String,
    pub subject: String,
    pub title: String,
    pub linear_precision: usize,
    pub angular_precision: usize,
}

impl DrawingFacts {
    pub fn of(doc: &Document, path: Option<&std::path::Path>) -> Self {
        let info = &doc.summary_info;
        let mut facts = Self {
            location: String::new(),
            file_name: String::new(),
            size: String::new(),
            created: String::new(),
            modified: String::new(),
            accessed: String::new(),
            // Minutes in the drawing, at least one.
            editing_time: ((doc.header.total_editing_time * 1440.0).round().max(1.0) as i64)
                .to_string(),
            author: info.author.clone(),
            comments: info.comments.clone(),
            revision: info.revision_number.clone(),
            last_saved_by: info.last_saved_by.clone(),
            hyperlink_base: info.hyperlink_base.clone(),
            keywords: info.keywords.clone(),
            subject: info.subject.clone(),
            title: info.title.clone(),
            linear_precision: doc.header.linear_unit_precision.clamp(0, 8) as usize,
            angular_precision: doc.header.angular_unit_precision.clamp(0, 8) as usize,
        };
        if let Some(path) = path {
            facts.location = path
                .parent()
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_default();
            facts.file_name = path
                .file_name()
                .map(|value| value.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Ok(meta) = std::fs::metadata(path) {
                facts.size = meta.len().to_string();
                let stamp = |time: std::io::Result<std::time::SystemTime>| {
                    time.ok().map(local_date_time).unwrap_or_default()
                };
                facts.created = stamp(meta.created());
                facts.modified = stamp(meta.modified());
                facts.accessed = stamp(meta.accessed());
            }
        }
        facts
    }
}

impl DrawingFacts {
    /// A length at the linear precision.
    fn linear(&self, v: f64) -> String {
        format!("{v:.prec$}", prec = self.linear_precision)
    }

    /// An angle in degrees at the angular precision; a full turn reads as zero.
    fn angle(&self, radians: f64) -> String {
        let step = 10f64.powi(self.angular_precision as i32);
        let degrees = (radians.to_degrees().rem_euclid(360.0) * step).round() / step;
        format!(
            "{:.prec$}",
            if degrees >= 360.0 { 0.0 } else { degrees },
            prec = self.angular_precision
        )
    }
}

/// A file time as the operating system's short date and long time.
fn local_date_time(time: std::time::SystemTime) -> String {
    let seconds = time
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs_f64())
        .unwrap_or_default();
    let julian = seconds / 86_400.0 + 2_440_587.5 + crate::entities::field::utc_offset_days();
    document::fields::format_dt_in(
        document::fields::julian_parts(julian),
        "%c",
        &crate::entities::field::os_date_locale(),
    )
}

fn color_text(color: &Color) -> String {
    match color {
        Color::ByLayer => "ByLayer".into(),
        Color::ByBlock => "ByBlock".into(),
        Color::None => "None".into(),
        Color::Index(index) => match index {
            1 => "Red".into(),
            2 => "Yellow".into(),
            3 => "Green".into(),
            4 => "Cyan".into(),
            5 => "Blue".into(),
            6 => "Magenta".into(),
            7 => "White".into(),
            other => other.to_string(),
        },
        Color::Rgb { r, g, b } => format!("{r},{g},{b}"),
    }
}

fn lineweight_text(weight: &document::types::LineWeight) -> String {
    use document::types::LineWeight;
    match weight {
        LineWeight::ByLayer => "ByLayer".into(),
        LineWeight::ByBlock => "ByBlock".into(),
        LineWeight::Default => "Default".into(),
        LineWeight::Value(hundredths) => format!("{:.2} mm", *hundredths as f64 / 100.0),
    }
}

/// The value of property `key` for an object, as the extraction shows it.
pub fn value(entity: &EntityType, key: &str, facts: &DrawingFacts, doc: &Document) -> String {
    let common = entity.common();
    if let Some(wanted) = key.strip_prefix(PROPERTY_SET_PREFIX) {
        let sets = property_sets::attached(doc, common.handle);
        let found = sets.iter().find_map(|(definition, set)| {
            let name = wanted.strip_prefix(definition.name.as_str())?.strip_prefix('.')?;
            let index = definition.properties.iter().find(|property| property.name == name)?.index;
            set.values.iter().find(|(known, _)| *known == index).map(|(_, value)| property_sets::shown(value))
        });
        return found.unwrap_or_default();
    }
    if let Some(general) = general_value(common, key, facts) {
        return general;
    }
    if let Some(tag) = key.strip_prefix(ATTRIBUTE_PREFIX) {
        return match entity {
            EntityType::Insert(insert) => insert_attribute_values(doc, insert)
                .remove(tag)
                .unwrap_or_default(),
            _ => String::new(),
        };
    }
    if key.starts_with("Parameter.") || key.starts_with("Lookup.") {
        return match entity {
            EntityType::Insert(insert) => dynamic_rows(doc, insert)
                .into_iter()
                .find(|(row_key, _, _)| row_key == key)
                .map(|(_, _, value)| value)
                .unwrap_or_default(),
            _ => String::new(),
        };
    }
    geometry_value(entity, key, facts)
}

/// The value of a property that every object has, or that the drawing file
/// has; `None` for any other property.
fn general_value(common: &document::entities::EntityCommon, key: &str, facts: &DrawingFacts) -> Option<String> {
    Some(match key {
        "Color" => color_text(&common.color),
        "Layer" => common.layer.clone(),
        "Linetype" => {
            if common.linetype.is_empty() {
                "ByLayer".into()
            } else {
                common.linetype.clone()
            }
        }
        "LinetypeScale" => facts.linear(common.linetype_scale),
        "LineWeight" => lineweight_text(&common.line_weight),
        "PlotStyleName" | "Material" => "ByLayer".into(),
        "EdgeStyleId" | "FaceStyleId" | "VisualStyleId" => "(0)".into(),
        "AcDxEntityHyperlink" => {
            common
                .extended_data
                .get_record("PE_URL")
                .and_then(|record| {
                    record.values.iter().find_map(|value| match value {
                        document::xdata::XDataValue::String(text) => Some(text.clone()),
                        _ => None,
                    })
                })
                .unwrap_or_default()
        }
        "AcDxDwgSummaryDwgAuthor" => facts.author.clone(),
        "AcDxDwgSummaryDwgComments" => facts.comments.clone(),
        "AcDxDwgSummaryDwgRevisionNumber" => facts.revision.clone(),
        "AcDxDwgSummaryDwgAccessed" => facts.accessed.clone(),
        "AcDxDwgSummaryDwgCreated" => facts.created.clone(),
        "AcDxDwgSummaryDwgLastSavedBy" => facts.last_saved_by.clone(),
        "AcDxDwgSummaryDwgLocation" => facts.location.clone(),
        "AcDxDwgSummaryDwgModified" => facts.modified.clone(),
        "AcDxDwgSummaryDwgName" => facts.file_name.clone(),
        "AcDxDwgSummaryDwgSize" => facts.size.clone(),
        "AcDxDwgSummaryDwgHyperLinkBase" => facts.hyperlink_base.clone(),
        "AcDxDwgSummaryDwgKeywords" => facts.keywords.clone(),
        "AcDxDwgSummaryDwgSubject" => facts.subject.clone(),
        "AcDxDwgSummaryDwgTitle" => facts.title.clone(),
        "AcDxDwgSummaryDwgTotalEditingTime" => facts.editing_time.clone(),
        _ => return None,
    })
}

/// The value of a property of the object's own shape or text.
fn geometry_value(entity: &EntityType, key: &str, facts: &DrawingFacts) -> String {
    let lin = |v: f64| facts.linear(v);
    let ang = |radians: f64| facts.angle(radians);
    match entity {
        EntityType::Line(line) => {
            let d = [
                line.end.x - line.start.x,
                line.end.y - line.start.y,
                line.end.z - line.start.z,
            ];
            match key {
                "Angle" => ang(d[1].atan2(d[0])),
                "Delta.X" => lin(d[0]),
                "Delta.Y" => lin(d[1]),
                "Delta.Z" => lin(d[2]),
                "EndPoint.X" => lin(line.end.x),
                "EndPoint.Y" => lin(line.end.y),
                "EndPoint.Z" => lin(line.end.z),
                "Length" => lin((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()),
                "StartPoint.X" => lin(line.start.x),
                "StartPoint.Y" => lin(line.start.y),
                "StartPoint.Z" => lin(line.start.z),
                "Thickness" => lin(line.thickness),
                _ => String::new(),
            }
        }
        EntityType::Circle(circle) => match key {
            "Area" => lin(std::f64::consts::PI * circle.radius * circle.radius),
            "Center.X" => lin(circle.center.x),
            "Center.Y" => lin(circle.center.y),
            "Center.Z" => lin(circle.center.z),
            "Circumference" => lin(std::f64::consts::TAU * circle.radius),
            "Diameter" => lin(2.0 * circle.radius),
            "Radius" => lin(circle.radius),
            "Thickness" => lin(circle.thickness),
            _ => String::new(),
        },
        EntityType::Arc(arc) => {
            let sweep = (arc.end_angle - arc.start_angle).rem_euclid(std::f64::consts::TAU);
            match key {
                "ArcLength" => lin(arc.radius * sweep),
                "Area" => lin(0.5 * arc.radius * arc.radius * (sweep - sweep.sin())),
                "Center.X" => lin(arc.center.x),
                "Center.Y" => lin(arc.center.y),
                "Center.Z" => lin(arc.center.z),
                "EndAngle" => ang(arc.end_angle),
                "Radius" => lin(arc.radius),
                "StartAngle" => ang(arc.start_angle),
                "TotalAngle" => ang(sweep),
                "Thickness" => lin(arc.thickness),
                _ => String::new(),
            }
        }
        EntityType::Text(text) => {
            let position = crate::entities::text::position(text);
            match key {
                "Height" => lin(text.height),
                "Oblique" => ang(text.oblique_angle),
                "Rotation" => ang(text.rotation),
                "TextStyleName" => text.style.clone(),
                "TextString" => text.value.clone(),
                "WidthFactor" => lin(text.width_factor),
                "Position.X" => lin(position.x),
                "Position.Y" => lin(position.y),
                "Position.Z" => lin(position.z),
                "Thickness" => lin(text.thickness),
                _ => String::new(),
            }
        }
        EntityType::MText(text) => match key {
            "Height" => lin(text.height),
            "Rotation" => ang(text.rotation),
            "TextStyleName" => text.style.clone(),
            "TextString" => text.value.clone(),
            "Position.X" => lin(text.insertion_point.x),
            "Position.Y" => lin(text.insertion_point.y),
            "Position.Z" => lin(text.insertion_point.z),
            _ => String::new(),
        },
        EntityType::LwPolyline(polyline) => match key {
            "Closed" => if polyline.is_closed { "Yes" } else { "No" }.into(),
            "Elevation" => lin(polyline.elevation),
            "Thickness" => lin(polyline.thickness),
            "Length" | "Area" => {
                use crate::entities::traits::MassPropsCalc;
                let props = polyline.mass_props();
                lin(if key == "Area" {
                    props.area
                } else {
                    props.perimeter
                })
            }
            _ => String::new(),
        },
        EntityType::Insert(insert) => match key {
            "Position.X" => lin(insert.insert_point.x),
            "Position.Y" => lin(insert.insert_point.y),
            "Position.Z" => lin(insert.insert_point.z),
            "Rotation" => ang(insert.rotation),
            "ScaleFactors.X" => lin(insert.x_scale()),
            "ScaleFactors.Y" => lin(insert.y_scale()),
            "ScaleFactors.Z" => lin(insert.z_scale()),
            _ => String::new(),
        },
        EntityType::Point(point) => match key {
            "Thickness" => lin(point.thickness),
            _ => String::new(),
        },
        _ => String::new(),
    }
}
