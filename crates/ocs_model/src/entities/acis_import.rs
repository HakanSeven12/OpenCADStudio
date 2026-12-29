//! ACIS text (SAT) files and Solidcore records as drawing objects.
//!
//! Each body of a file becomes one object: a closed solid a 3DSOLID, a sheet
//! whose faces all lie on planes a REGION, any other sheet a SURFACE.

use document::entities::acis::{SatDocument, SatFace, Sidedness};
use document::entities::{AcisData, Region, Solid3D, Surface, SurfaceKind};
use document::EntityType;

/// What a body restores as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Solid,
    Region,
    Surface,
}

fn class(document: &SatDocument) -> Option<Class> {
    let faces: Vec<SatFace<'_>> = document
        .records
        .iter()
        .filter_map(SatFace::from_record)
        .collect();
    if faces.is_empty() {
        return None;
    }
    if faces
        .iter()
        .all(|face| face.sidedness() != Sidedness::Double)
    {
        return Some(Class::Solid);
    }
    let planar = faces.iter().all(|face| {
        face.surface()
            .index()
            .and_then(|at| document.record(at))
            .is_some_and(|surface| surface.entity_type == "plane-surface")
    });
    Some(if planar {
        Class::Region
    } else {
        Class::Surface
    })
}

/// One body's document as its drawing object.
fn entity(document: &SatDocument) -> Option<EntityType> {
    entity_as(document, class(document)?)
}

fn entity_as(document: &SatDocument, class: Class) -> Option<EntityType> {
    Some(match class {
        Class::Solid => {
            let mut solid = Solid3D::new();
            solid.set_sat_document(document);
            EntityType::Solid3D(Box::new(solid))
        }
        Class::Region => {
            let mut region = Region::new();
            region.set_sat_document(document);
            EntityType::Region(Box::new(region))
        }
        Class::Surface => {
            let mut surface = Surface::new(SurfaceKind::Generic);
            surface.acis_data = AcisData::from_sat(&document.to_sat_string());
            EntityType::Surface(Box::new(surface))
        }
    })
}

/// The objects of an ACIS text file, one per body with faces; `None` when
/// the text is no ACIS data.
pub fn sat_entities(text: &str) -> Option<Vec<EntityType>> {
    let document = SatDocument::parse(text).ok()?;
    Some(document.split_bodies().iter().filter_map(entity).collect())
}

/// The value of an ACIS colour attribute: the index (0 by block), or the
/// index nearest a true colour.
fn attribute_index(color: document::types::Color) -> i64 {
    match color {
        document::types::Color::Index(index) => i64::from(index),
        document::types::Color::Rgb { r, g, b } => i64::from(document::types::nearest_aci(r, g, b)),
        _ => 0,
    }
}

/// A true colour packed as a 32-bit colour value: the true-colour flag
/// byte, then red, green and blue.
pub fn packed_true_colour(r: u8, g: u8, b: u8) -> i32 {
    ((0xC2u32 << 24) | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)) as i32
}

/// Hangs colour attributes on a record: a true colour first, then its
/// index, as imported models carry them.
fn paint_record(
    document: &mut document::entities::acis::SatDocument,
    owner: usize,
    color: document::types::Color,
) {
    use document::entities::acis::{SatPointer, SatRecord, SatToken};
    let mut chain: Vec<(&str, i64)> = Vec::new();
    if let document::types::Color::Rgb { r, g, b } = color {
        chain.push((
            "truecolor-adesk-attrib",
            i64::from(packed_true_colour(r, g, b)),
        ));
    }
    chain.push(("color-adesk-attrib", attribute_index(color)));
    let Some(existing) = document.record(owner).map(|record| record.attribute) else {
        return;
    };
    let first = document.record_count() as i32;
    let count = chain.len() as i32;
    for (k, (kind, value)) in chain.into_iter().enumerate() {
        let at = first + k as i32;
        let next = if k as i32 + 1 < count {
            SatPointer::new(at + 1)
        } else {
            existing
        };
        let previous = if k == 0 {
            SatPointer::NULL
        } else {
            SatPointer::new(at - 1)
        };
        let mut record = SatRecord::new(-1, kind);
        record.tokens = vec![
            SatToken::Pointer(next),
            SatToken::Pointer(previous),
            SatToken::Pointer(SatPointer::new(owner as i32)),
            SatToken::Integer(value),
        ];
        document.add_record(record);
    }
    if let Some(record) = document.record_mut(owner) {
        record.attribute = SatPointer::new(first);
    }
}

/// Gives the faces and edges of `body`, written into `document` by
/// [`solid_to_sat`](crate::entities::acis_export::solid_to_sat), colours of their own, by record index.
pub fn paint_body(
    document: &mut document::entities::acis::SatDocument,
    body: &ocs_solid::model::Brep,
    faces: &std::collections::HashMap<u32, document::types::Color>,
    edges: &std::collections::HashMap<u32, document::types::Color>,
) {
    // The writer puts faces and edges in the record's own order.
    let records = |kind: &str| -> Vec<usize> {
        (0..document.record_count())
            .filter(|&at| document.record(at).is_some_and(|r| r.entity_type == kind))
            .collect()
    };
    let face_records = records("face");
    let edge_records = records("edge");
    for (index, at) in (0..body.faces.len() as u32).zip(face_records) {
        if let Some(color) = faces.get(&index) {
            paint_record(document, at, *color);
        }
    }
    for (index, at) in (0..body.edges.len() as u32).zip(edge_records) {
        if let Some(color) = edges.get(&index) {
            paint_record(document, at, *color);
        }
    }
}

/// The record that gives a face a material of its own (measured): the face, the handle of the
/// material and a zero.
const FACE_MATERIAL: &str = "material-adesk-attrib";

/// Gives the faces of `body`, written into `document` as for [`paint_body`], materials of their
/// own, by record index.
pub fn paint_materials(
    document: &mut document::entities::acis::SatDocument,
    body: &ocs_solid::model::Brep,
    faces: &std::collections::HashMap<u32, document::Handle>,
) {
    use document::entities::acis::{SatPointer, SatRecord, SatToken};
    let records: Vec<usize> = (0..document.record_count())
        .filter(|&at| document.record(at).is_some_and(|r| r.entity_type == "face"))
        .collect();
    for (index, owner) in (0..body.faces.len() as u32).zip(records) {
        let (Some(material), Some(next)) =
            (faces.get(&index), document.record(owner).map(|record| record.attribute))
        else {
            continue;
        };
        let at = SatPointer::new(document.record_count() as i32);
        let mut record = SatRecord::new(-1, FACE_MATERIAL);
        record.tokens = vec![
            SatToken::Pointer(next),
            SatToken::Pointer(SatPointer::NULL),
            SatToken::Pointer(SatPointer::new(owner as i32)),
            SatToken::Integer(material.value() as i64),
            SatToken::Integer(0),
        ];
        document.add_record(record);
        // The attribute that was first now follows this one.
        let follower = next.index().and_then(|index| document.record_mut(index));
        if let Some(previous) = follower.and_then(|record| record.tokens.get_mut(1)) {
            *previous = SatToken::Pointer(at);
        }
        if let Some(record) = document.record_mut(owner) {
            record.attribute = at;
        }
    }
}

/// The materials faces have of their own in `document`, by the SAT record of the face.
fn face_materials(
    document: &document::entities::acis::SatDocument,
) -> impl Iterator<Item = (i32, document::Handle)> + '_ {
    document
        .records
        .iter()
        .filter(|record| record.entity_type == FACE_MATERIAL)
        .filter_map(|record| {
            let owner = record.token_pointer(2)?.0;
            let handle = record.token(3)?.as_integer()?;
            (owner >= 0 && handle > 0).then(|| (owner, document::Handle::new(handle as u64)))
        })
}

/// The materials a read body's faces have of their own, by record index.
pub fn body_materials(
    document: &document::entities::acis::SatDocument,
    body: &ocs_solid::Lifted,
) -> std::collections::HashMap<u32, document::Handle> {
    let owned: std::collections::HashMap<i32, document::Handle> = face_materials(document).collect();
    body.face_records
        .iter()
        .enumerate()
        .filter_map(|(index, record)| Some((index as u32, *owned.get(&(*record as i32))?)))
        .collect()
}

/// The document of `entity`'s ACIS data, when faces of it name materials.
fn material_document(entity: &EntityType) -> Option<document::entities::acis::SatDocument> {
    let acis = match entity {
        EntityType::Solid3D(solid) => &solid.acis_data,
        EntityType::Region(region) => &region.acis_data,
        EntityType::Surface(surface) => &surface.acis_data,
        EntityType::Body(body) => &body.acis_data,
        _ => return None,
    };
    // Reading a body takes long, and most name none. Binary data keeps the
    // parts of a record's name apart, so only the first is looked for.
    let data = if acis.is_binary { acis.sab_data.as_slice() } else { acis.sat_data.as_bytes() };
    let name = b"material";
    data.windows(name.len()).any(|part| part == name).then(|| crate::entities::solid3d::acis_document(acis))?
}

/// The materials the faces of `entity` name in its ACIS data.
pub fn materials_named(entity: &EntityType) -> Vec<document::Handle> {
    material_document(entity)
        .map_or(Vec::new(), |document| face_materials(&document).map(|(_, handle)| handle).collect())
}

/// Points the materials the faces of `entity` name at what `target` gives for
/// them; a face whose material has none there names none.
pub fn repoint_materials(
    entity: &mut EntityType,
    target: impl Fn(document::Handle) -> Option<document::Handle>,
) {
    let Some(mut document) = material_document(entity) else {
        return;
    };
    let mut changed = false;
    for at in 0..document.record_count() {
        if document.record(at).is_none_or(|record| record.entity_type != FACE_MATERIAL) {
            continue;
        }
        let Some(token) = document.record_mut(at).and_then(|record| record.tokens.get_mut(3)) else {
            continue;
        };
        let Some(old) = token.as_integer().filter(|handle| *handle > 0) else {
            continue;
        };
        let new = target(document::Handle::new(old as u64)).map_or(0, |handle| handle.value() as i64);
        if new != old {
            *token = document::entities::acis::SatToken::Integer(new);
            changed = true;
        }
    }
    if !changed {
        return;
    }
    let data = AcisData::from_sat_document(&document);
    match entity {
        EntityType::Solid3D(solid) => solid.acis_data = data,
        EntityType::Region(region) => region.acis_data = data,
        EntityType::Surface(surface) => surface.acis_data = data,
        EntityType::Body(body) => body.acis_data = data,
        _ => {}
    }
}

/// The colours a read body's faces and edges carry of their own, by record index, found
/// through the SAT records each was read from.
pub fn body_colors(
    document: &document::entities::acis::SatDocument,
    body: &ocs_solid::Lifted,
) -> (
    std::collections::HashMap<u32, document::types::Color>,
    std::collections::HashMap<u32, document::types::Color>,
) {
    let mut owned = std::collections::HashMap::new();
    // A true colour outranks the index beside it, so it is read last.
    for kind in ["color-adesk-attrib", "truecolor-adesk-attrib"] {
        for record in document.records.iter().filter(|record| record.entity_type == kind) {
            let (Some(owner), Some(value)) = (
                record.token_pointer(2).map(|pointer| pointer.0),
                record.token(3).and_then(|token| token.as_integer()),
            ) else {
                continue;
            };
            let color = if kind == "truecolor-adesk-attrib" {
                document::types::Color::from_true_color_value(((value & 0x00FF_FFFF) | 0x0100_0000) as i32)
            } else if (1..=255).contains(&value) {
                document::types::Color::from_index(value as i16)
            } else {
                continue;
            };
            owned.insert(owner, color);
        }
    }
    let faces = body
        .face_records
        .iter()
        .enumerate()
        .filter_map(|(index, record)| Some((index as u32, *owned.get(&(*record as i32))?)))
        .collect();
    let edges = body
        .edge_records
        .iter()
        .enumerate()
        .filter_map(|(index, record)| Some((index as u32, *owned.get(&((*record)? as i32))?)))
        .collect();
    (faces, edges)
}

/// A record as its drawing object in `colour` (by block when `None`), with the faces given a
/// colour of their own carrying it, and the edges bounding those faces carrying it too. A
/// `sheet` is a SURFACE however flat it is.
pub fn painted_body_entity(
    body: &ocs_solid::model::Brep,
    colour: Option<document::types::Color>,
    faces: &[Option<document::types::Color>],
    sheet: bool,
) -> Option<EntityType> {
    let mut document = crate::entities::acis_export::solid_to_sat(body)?;
    let base = colour.unwrap_or(document::types::Color::ByBlock);
    let own: std::collections::HashMap<u32, document::types::Color> = faces
        .iter()
        .enumerate()
        .filter_map(|(index, color)| Some((index as u32, (*color)?)))
        .collect();
    let bounding: std::collections::HashMap<u32, document::types::Color> = ocs_solid::model::edge_faces(body)
        .into_iter()
        .enumerate()
        .filter_map(|(edge, faces)| Some((edge as u32, faces.iter().find_map(|f| own.get(f).copied())?)))
        .collect();
    paint_body(&mut document, body, &own, &bounding);
    let mut entity = if sheet {
        entity_as(&document, Class::Surface)?
    } else {
        entity(&document)?
    };
    entity.common_mut().color = base;
    Some(entity)
}

#[cfg(test)]
mod material_tests {
    use super::*;
    use document::Handle;
    use std::collections::HashMap;

    /// Written as measured, `$-1 -1 $-1 $-1 $face handle 0`, before the colour the face
    /// has, and read back on the same face.
    #[test]
    fn a_face_gets_a_material_of_its_own() {
        let body = ocs_solid::model::make_box([0.0; 3], [100.0, 60.0, 40.0]).unwrap();
        let mut sat = crate::entities::acis_export::solid_to_sat(&body).unwrap();
        let red = document::types::Color::from_index(1);
        paint_body(&mut sat, &body, &HashMap::from([(2, red), (4, red)]), &HashMap::new());
        let own = HashMap::from([(2, Handle::new(0x62)), (3, Handle::new(0x63))]);
        paint_materials(&mut sat, &body, &own);
        let sat = SatDocument::parse(&sat.to_sat_string()).unwrap();
        let written: Vec<_> = sat.records.iter().filter(|r| r.entity_type == FACE_MATERIAL).collect();
        assert_eq!(written.len(), 2);
        for record in written {
            assert_eq!(record.tokens.len(), 5, "{record:?}");
            assert_eq!(record.token(4).and_then(|token| token.as_integer()), Some(0));
        }
        let (bodies, loss) = ocs_solid::lift(&sat);
        assert!(loss.is_empty());
        let named: Vec<_> = body_materials(&sat, &bodies[0]).into_values().collect();
        assert_eq!(named.len(), 2);
        assert_eq!(body_colors(&sat, &bodies[0]).0.len(), 2, "the colours stay");
        let mut solid = Solid3D::new();
        solid.set_sat_document(&sat);
        let mut entity = EntityType::Solid3D(Box::new(solid));
        let binary = document::entities::acis::SabWriter::write(&sat);
        let binary = EntityType::Solid3D(Box::new(Solid3D::from_sab(binary)));
        assert_eq!(materials_named(&binary).len(), 2, "binary data too");
        let mut found = materials_named(&entity);
        found.sort_unstable();
        assert_eq!(found, [Handle::new(0x62), Handle::new(0x63)]);

        // In another drawing each names the material there, or none.
        repoint_materials(&mut entity, |old| (old == Handle::new(0x62)).then_some(Handle::new(0x99)));
        assert_eq!(materials_named(&entity), [Handle::new(0x99)]);
    }
}
