//! Property sets: named values of the user's own on any object, as
//! `document::classes::aec::property_set` reads and writes them.

pub use document::classes::aec::property_set::{
    add_properties, add_property_set_definition, detach_property_set, property_set_definitions, property_sets,
    remove_property, set_property_values, Attachment, NewProperty, PropertyDefinition, PropertyKind, PropertySet,
    PropertySetDefinition, PropertyValue,
};
use document::classes::aec::property_set::{
    apply_definition_to, attach_property_sets, property_set_definition, set_property_set_objects,
};
pub use document::classes::aec::property_tag::{set_property_tag_texts, TagAttribute};
use document::classes::aec::property_tag::{add_property_tags, property_tags, NewPropertyTag};
use document::entities::{AttributeDefinition, Dimension, EntityCommon, EntityType, SurfaceKind};
use document::types::Vector3;
use document::{Document, Handle};

/// What a new definition applies to: the drawing's own objects. An
/// application's object joins the list when a set is attached to it.
pub const DRAWN: &[&str] = &[
    "AcDbLine", "AcDbPolyline", "AcDb2dPolyline", "AcDb3dPolyline", "AcDbCircle", "AcDbArc", "AcDbEllipse",
    "AcDbSpline", "AcDbHelix", "AcDbPoint", "AcDbRay", "AcDbXline", "AcDbMline", "AcDbText", "AcDbMText",
    "AcDbHatch", "AcDbBlockReference", "AcDbTable", "AcDbLeader", "AcDbMLeader", "AcDbFcf", "AcDbTrace",
    "AcDbFace", "AcDbRasterImage", "AcDbWipeout", "AcDbViewport", "AcDb3dSolid", "AcDbRegion", "AcDbBody",
    "AcDbSurface", "AcDbPlaneSurface", "AcDbExtrudedSurface", "AcDbLoftedSurface", "AcDbRevolvedSurface",
    "AcDbSweptSurface", "AcDbNurbSurface", "AcDbSubDMesh", "AcDbPolyFaceMesh", "AcDbPolygonMesh",
    "AcDbRotatedDimension", "AcDbAlignedDimension", "AcDbRadialDimension", "AcDbDiametricDimension",
    "AcDb2LineAngularDimension", "AcDb3PointAngularDimension", "AcDbOrdinateDimension", "AcDbArcDimension",
    "AcDbRadialDimensionLarge",
];

/// The class a definition lists `entity` by; `None` for one that takes no set.
pub fn class_name(entity: &EntityType) -> Option<&str> {
    Some(match entity {
        EntityType::Line(_) => "AcDbLine",
        EntityType::LwPolyline(_) => "AcDbPolyline",
        EntityType::Polyline2D(_) => "AcDb2dPolyline",
        EntityType::Polyline3D(_) => "AcDb3dPolyline",
        EntityType::Circle(_) => "AcDbCircle",
        EntityType::Arc(_) => "AcDbArc",
        EntityType::Ellipse(_) => "AcDbEllipse",
        EntityType::Spline(_) => "AcDbSpline",
        EntityType::Helix(_) => "AcDbHelix",
        EntityType::Point(_) => "AcDbPoint",
        EntityType::Ray(_) => "AcDbRay",
        EntityType::XLine(_) => "AcDbXline",
        EntityType::MLine(_) => "AcDbMline",
        EntityType::Text(_) => "AcDbText",
        EntityType::MText(_) => "AcDbMText",
        EntityType::Hatch(_) => "AcDbHatch",
        EntityType::Insert(_) => "AcDbBlockReference",
        EntityType::Table(_) => "AcDbTable",
        EntityType::Leader(_) => "AcDbLeader",
        EntityType::MultiLeader(_) => "AcDbMLeader",
        EntityType::Tolerance(_) => "AcDbFcf",
        EntityType::Solid(_) => "AcDbTrace",
        EntityType::Face3D(_) => "AcDbFace",
        EntityType::RasterImage(_) => "AcDbRasterImage",
        EntityType::Wipeout(_) => "AcDbWipeout",
        EntityType::Viewport(_) => "AcDbViewport",
        EntityType::Solid3D(_) => "AcDb3dSolid",
        EntityType::Region(_) => "AcDbRegion",
        EntityType::Body(_) => "AcDbBody",
        EntityType::Surface(surface) => match surface.kind {
            SurfaceKind::Plane => "AcDbPlaneSurface",
            SurfaceKind::Extruded => "AcDbExtrudedSurface",
            SurfaceKind::Lofted => "AcDbLoftedSurface",
            SurfaceKind::Revolved => "AcDbRevolvedSurface",
            SurfaceKind::Swept => "AcDbSweptSurface",
            SurfaceKind::Nurb => "AcDbNurbSurface",
            _ => "AcDbSurface",
        },
        EntityType::Mesh(_) => "AcDbSubDMesh",
        EntityType::PolyfaceMesh(_) => "AcDbPolyFaceMesh",
        EntityType::PolygonMesh(_) => "AcDbPolygonMesh",
        EntityType::Dimension(dimension) => match &**dimension {
            Dimension::Linear(_) => "AcDbRotatedDimension",
            Dimension::Aligned(_) => "AcDbAlignedDimension",
            Dimension::Radius(_) => "AcDbRadialDimension",
            Dimension::Diameter(_) => "AcDbDiametricDimension",
            Dimension::Angular2Ln(_) => "AcDb2LineAngularDimension",
            Dimension::Angular3Pt(_) => "AcDb3PointAngularDimension",
            Dimension::Ordinate(_) => "AcDbOrdinateDimension",
            Dimension::Arc(_) => "AcDbArcDimension",
            Dimension::LargeRadial(_) => "AcDbRadialDimensionLarge",
        },
        EntityType::Extended(extended) => {
            let (_, record) = extended.data.toolset_record()?;
            record.cpp_class_name.as_str()
        }
        _ => return None,
    })
}

/// The sets on `object`, each with its definition.
pub fn attached(document: &Document, object: Handle) -> Vec<(PropertySetDefinition, PropertySet)> {
    property_sets(document, object)
        .into_iter()
        .filter_map(|set| Some((property_set_definition(document, set.definition)?, set)))
        .collect()
}

pub fn definition_named(document: &Document, name: &str) -> Option<PropertySetDefinition> {
    property_set_definitions(document).into_iter().find(|known| known.name.eq_ignore_ascii_case(name))
}

/// A value as the palette and an extraction show it.
pub fn shown(value: &PropertyValue) -> String {
    match value {
        PropertyValue::Integer(value) => value.to_string(),
        PropertyValue::Real(value) => value.to_string(),
        PropertyValue::Text(value) => value.clone(),
        PropertyValue::Bool(value) => if *value { "Yes" } else { "No" }.to_string(),
    }
}

/// The value typed for a property of `kind`; `None` when it does not read.
pub fn typed(kind: PropertyKind, text: &str) -> Option<PropertyValue> {
    let trimmed = text.trim();
    Some(match kind {
        PropertyKind::Text => PropertyValue::Text(text.to_string()),
        PropertyKind::Integer | PropertyKind::AutoIncrement => PropertyValue::Integer(trimmed.parse().ok()?),
        PropertyKind::Real => {
            PropertyValue::Real(trimmed.replace(',', ".").parse().ok().filter(|value: &f64| value.is_finite())?)
        }
        PropertyKind::TrueFalse => match trimmed.to_ascii_lowercase().as_str() {
            "yes" | "y" | "true" | "1" => PropertyValue::Bool(true),
            "no" | "n" | "false" | "0" => PropertyValue::Bool(false),
            _ => return None,
        },
        PropertyKind::Other(_) => return None,
    })
}

/// Attaches `definition` to each of `objects` that has no set of it yet and
/// can take one; returns how many did. A numbering property goes on from
/// the highest number in the drawing.
pub fn attach(document: &mut Document, definition: &PropertySetDefinition, objects: &[Handle]) -> Result<usize, String> {
    let mut takers = Vec::new();
    let mut classes: Vec<String> = Vec::new();
    for &object in objects {
        let Some(class) = document.get_entity(object).and_then(class_name) else { continue };
        if property_sets(document, object).iter().any(|set| set.definition == definition.handle) {
            continue;
        }
        if !definition.applies_to.iter().chain(&classes).any(|known| known == class) {
            classes.push(class.to_string());
        }
        takers.push(object);
    }
    if takers.is_empty() {
        return Ok(0);
    }
    let numbered: Vec<(i32, i32)> = definition
        .properties
        .iter()
        .filter(|property| property.kind == PropertyKind::AutoIncrement && !property.automatic)
        .map(|property| (property.index, next_number(document, definition.handle, property)))
        .collect();
    let values = |at: usize| numbered.iter().map(|(index, first)| (*index, PropertyValue::Integer(first + at as i32))).collect();
    let attachments: Vec<Attachment> = takers.iter().enumerate().map(|(at, &object)| (object, values(at))).collect();
    for class in &classes {
        apply_definition_to(document, definition.handle, class).map_err(|error| error.to_string())?;
    }
    attach_property_sets(document, definition.handle, &attachments).map_err(|error| error.to_string())?;
    Ok(takers.len())
}

fn next_number(document: &Document, definition: Handle, property: &PropertyDefinition) -> i32 {
    let first = match property.default {
        Some(PropertyValue::Integer(first)) => first,
        _ => 1,
    };
    let used = document
        .entities()
        .filter(|entity| entity.common().xdictionary_handle.is_some())
        .flat_map(|entity| property_sets(document, entity.common().handle))
        .filter(|set| set.definition == definition)
        .flat_map(|set| set.values)
        .filter_map(|(index, value)| match value {
            PropertyValue::Integer(value) if index == property.index => Some(value.saturating_add(1)),
            _ => None,
        });
    used.max().map_or(first, |next| next.max(first))
}

/// Gives the sets of copied objects, which still name the objects they were
/// copied from, their own.
pub fn adopt_copies(document: &mut Document, copies: impl IntoIterator<Item = Handle>) {
    let stale: Vec<(Handle, Handle)> = copies
        .into_iter()
        .filter(|copy| document.get_entity(*copy).is_some_and(|entity| entity.common().xdictionary_handle.is_some()))
        .flat_map(|copy| property_sets(document, copy).into_iter().map(move |set| (set.handle, set.object, copy)))
        .filter(|(_, named, copy)| named != copy)
        .map(|(set, _, copy)| (set, copy))
        .collect();
    if !stale.is_empty() {
        // A set that cannot be rewritten stays as it was copied.
        let _ = set_property_set_objects(document, &stale);
    }
}

/// Whether `object` is the record of a set. A paste leaves it behind and
/// carries its values instead ([`paste`]).
pub fn is_set(object: &document::objects::ObjectType) -> bool {
    object.toolset_record().is_some_and(|(_, record)| record.cpp_class_name == "AecDbPropertySet")
}

/// Attaches the `carried` sets of a pasted object: by the drawing's own
/// definition of the name, else by one made like the source's. A property
/// the drawing's definition lacks stays behind.
pub fn paste(document: &mut Document, object: Handle, carried: &[(PropertySetDefinition, PropertySet)]) {
    for (source, set) in carried {
        let _ = paste_set(document, object, source, set);
    }
}

fn paste_set(document: &mut Document, object: Handle, source: &PropertySetDefinition, set: &PropertySet) -> Option<()> {
    let known = match definition_named(document, &source.name) {
        Some(known) => known,
        None => {
            let classes: Vec<&str> = source.applies_to.iter().map(String::as_str).collect();
            let properties: Vec<NewProperty> = source
                .properties
                .iter()
                .filter(|property| !property.automatic)
                .filter_map(|property| {
                    let default = property.default.clone().filter(|value| property.kind.holds(value))?;
                    let (name, description) = (property.name.clone(), property.description.clone());
                    Some(NewProperty { name, description, kind: property.kind, default })
                })
                .collect();
            let made = add_property_set_definition(document, &source.name, &source.description, &classes, &properties);
            property_set_definition(document, made.ok()?)?
        }
    };
    let values = set.values.iter().filter_map(|(index, value)| {
        let name = &source.properties.iter().find(|property| property.index == *index)?.name;
        let target = known.properties.iter().find(|property| property.name.eq_ignore_ascii_case(name))?;
        target.kind.holds(value).then(|| (target.index, value.clone()))
    });
    let values = values.collect();
    attach_property_sets(document, known.handle, &[(object, values)]).ok().map(|_| ())
}

// ── Tags ────────────────────────────────────────────────────────────────────

/// What a tag shows for an object without the property.
const NO_VALUE: &str = "?";

/// The name of the attribute that shows `property` of the set `set`.
fn attribute_name(set: &str, property: &str) -> String {
    format!("{set}:{property}").to_uppercase()
}

/// The text a tag shows for `property` of the set `set` on `object`.
fn tag_text(document: &Document, object: Handle, set: &str, property: &str) -> String {
    let held = attached(document, object).into_iter().find(|(known, _)| known.name.eq_ignore_ascii_case(set));
    let value = held.and_then(|(known, held)| {
        let index = known.properties.iter().find(|known| known.name.eq_ignore_ascii_case(property))?.index;
        held.values.into_iter().find(|(known, _)| *known == index)
    });
    value.map_or_else(|| NO_VALUE.to_string(), |(_, value)| shown(&value))
}

/// Writes the values of `properties` of the set `set` into the tags that show
/// them: those of `objects`, or of every object that has the set. A tag can
/// also show a set of its object's style, so `objects` are to be the ones that
/// have the set, or had it. Returns the tags that changed.
pub fn refresh_tags(
    document: &mut Document,
    set: &str,
    properties: &[&str],
    objects: Option<&[Handle]>,
) -> Vec<Handle> {
    let names: Vec<(String, &str)> =
        properties.iter().map(|property| (attribute_name(set, property), *property)).collect();
    let has_set =
        |object: Handle| attached(document, object).iter().any(|(known, _)| known.name.eq_ignore_ascii_case(set));
    let mut changes = Vec::new();
    for tag in property_tags(document) {
        if !objects.map_or_else(|| has_set(tag.object), |objects| objects.contains(&tag.object)) {
            continue;
        }
        let texts: Vec<TagAttribute> = tag
            .attributes
            .into_iter()
            .filter_map(|shown| {
                let name = shown.tag.to_uppercase();
                let (_, property) = names.iter().find(|(known, _)| *known == name)?;
                let text = tag_text(document, tag.object, set, property);
                (text != shown.text).then_some(TagAttribute { tag: shown.tag, text })
            })
            .collect();
        if !texts.is_empty() {
            changes.push((tag.handle, texts));
        }
    }
    // Tags that cannot be written keep the text they have.
    match changes.is_empty() || set_property_tag_texts(document, &changes).is_err() {
        true => Vec::new(),
        false => changes.into_iter().map(|(tag, _)| tag).collect(),
    }
}

/// The name of the block a tag of `property` uses.
pub fn tag_block_name(set: &str, property: &str) -> String {
    let forbidden = |c: char| c.is_control() || "<>/\\\":;?*|,=`".contains(c);
    format!("{set} {property} Tag").replace(forbidden, "_")
}

/// The one attribute of a new tag block, `height` 1.
pub fn tag_attribute(set: &str, property: &str, style: &str) -> EntityType {
    let mut shown = AttributeDefinition::new(attribute_name(set, property), property.to_string(), NO_VALUE.to_string());
    shown.height = 1.0;
    shown.text_style = style.to_string();
    // The tag's own colour, not the one of layer 0.
    shown.common.color = document::types::Color::ByBlock;
    EntityType::AttributeDefinition(Box::new(shown))
}

/// The ones of `objects` that hold a value of `property` and have no tag that
/// shows it.
pub fn untagged(document: &Document, set: &str, property: &PropertyDefinition, objects: &[Handle]) -> Vec<Handle> {
    let name = attribute_name(set, &property.name);
    let tagged: Vec<Handle> = property_tags(document)
        .into_iter()
        .filter(|tag| tag.attributes.iter().any(|shown| shown.tag.to_uppercase() == name))
        .map(|tag| tag.object)
        .collect();
    let holds = |object: Handle| {
        let mut sets = attached(document, object).into_iter().filter(|(known, _)| known.name.eq_ignore_ascii_case(set));
        sets.any(|(_, held)| held.values.iter().any(|(index, _)| *index == property.index))
    };
    objects.iter().copied().filter(|object| !tagged.contains(object) && holds(*object)).collect()
}

/// Places a tag of `block`, a block with the attribute of `property`, beside
/// the upper right corner of each object. The tags are `height` high, look
/// like `common` and lie in the space of their object.
pub fn add_tags(
    document: &mut Document,
    set: &str,
    property: &str,
    objects: &[Handle],
    common: &EntityCommon,
    height: f64,
    new_id: impl Fn() -> String,
) -> Result<Vec<Handle>, String> {
    let name = tag_block_name(set, property);
    let block = document.block_records.get(&name).map(|record| record.handle).ok_or("no block of the tag")?;
    let tag = attribute_name(set, property);
    let tags = objects
        .iter()
        .filter_map(|&object| {
            let entity = document.get_entity(object)?;
            let (low, high) = crate::entities::bounds::entity_bounds_in(document, entity);
            let mut common = common.clone();
            common.owner_handle = entity.common().owner_handle;
            Some(NewPropertyTag {
                object,
                common,
                origin: Vector3::new(high[0] + height / 2.0, high[1] + height / 2.0, low[2]),
                scale: height,
                identifier: new_id(),
                texts: vec![TagAttribute { tag: tag.clone(), text: tag_text(document, object, set, property) }],
            })
        })
        .collect();
    add_property_tags(document, &name, block, tags).map_err(|error| error.to_string())
}
