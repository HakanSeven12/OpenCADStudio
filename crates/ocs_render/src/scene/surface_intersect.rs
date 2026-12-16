//! SURFACEINTERSECT: where two TIN surfaces cross, kept live.
//!
//! The crossing strings are 3D polylines in an anonymous block, drawn by one
//! reference at the origin. The reference keeps the two surfaces and the
//! shortest string kept (XDATA [`SURFACE_INTERSECT_APP`]); when either
//! surface changes, the block's polylines are worked out again. EXPLODE
//! leaves the plain 3D polylines, for export. The strings are exact
//! (`ocs_tin::intersect_triangles`, the volume surface's overlay): every point is on
//! both surfaces. Where the surfaces coincide over an area, the edge of that
//! area is a polyline too, in grey.

use ocs_model::entities::civil::{drawing_point, engine_source, metres_per_unit};
use ocs_tin::SurfaceIntersection;
use document::entities::{Block, BlockEnd, Insert, Polyline3D};
use document::tables::BlockRecord;
use document::types::{Color, Vector3};
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};

/// The application name under which an intersection keeps its surfaces.
pub const SURFACE_INTERSECT_APP: &str = "OCS_SURFACEINTERSECT";

/// The XDATA record's first value: what the reference is.
const KIND: &str = "SURFACEINTERSECT";

/// The colour of the edge of an area where the surfaces coincide (grey).
const COINCIDENT_COLOUR: u8 = 8;

/// What an intersection is worked out from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntersectionLink {
    pub a: Handle,
    pub b: Handle,
    /// Strings shorter than this (drawing units, 3D) are left out.
    pub min_length: f64,
}

/// The intersection a reference keeps, if it is one.
pub fn link_of(entity: &EntityType) -> Option<IntersectionLink> {
    let EntityType::Insert(_) = entity else {
        return None;
    };
    let record = entity
        .common()
        .extended_data
        .records()
        .iter()
        .find(|record| record.application_name == SURFACE_INTERSECT_APP)?;
    let mut values = record.values.iter();
    match values.next()? {
        XDataValue::String(kind) if kind == KIND => {}
        _ => return None,
    }
    let (
        Some(XDataValue::Handle(a)),
        Some(XDataValue::Handle(b)),
        Some(XDataValue::Real(min_length)),
    ) = (values.next(), values.next(), values.next())
    else {
        return None;
    };
    Some(IntersectionLink {
        a: *a,
        b: *b,
        min_length: *min_length,
    })
}

/// What an intersection holds, for the command's report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IntersectionReport {
    /// Crossing strings (the coincident areas' edges not counted).
    pub strings: usize,
    /// How many crossing strings close on themselves.
    pub closed: usize,
    /// The crossing strings' total 3D length.
    pub length: f64,
    /// The coincident areas' edges.
    pub coincident_edges: usize,
    /// The plan area where the surfaces coincide.
    pub coincident_area: f64,
}

impl IntersectionReport {
    fn of(result: &SurfaceIntersection) -> IntersectionReport {
        IntersectionReport {
            strings: result.crossings().count(),
            closed: result.crossings().filter(|s| s.closed).count(),
            length: result.crossing_length(),
            coincident_edges: result.strings.iter().filter(|s| s.coincident).count(),
            coincident_area: result.coincident_area,
        }
    }
}

/// Where surfaces `a` and `b` cross, by the surface engine. Refused when
/// either is not a surface with triangles, or they are the same one.
fn intersection(document: &Document, a: Handle, b: Handle, min_length: f64) -> Result<SurfaceIntersection, String> {
    if a == b {
        return Err("a surface cannot be intersected with itself".into());
    }
    let (ta, tb) = (engine_source(document, a)?, engine_source(document, b)?);
    ocs_tin::intersect_triangles(&ta, &tb, metres_per_unit(document), min_length).map_err(|e| e.0)
}

/// Where surfaces `a` and `b` cross, without changing the drawing. Refused
/// when either is not a surface or they are the same one.
pub fn compute(
    document: &Document,
    a: Handle,
    b: Handle,
    min_length: f64,
) -> Result<SurfaceIntersection, String> {
    intersection(document, a, b, min_length)
}

/// Adds the live intersection of surfaces `a` and `b` on `layer`: the
/// strings in a new anonymous block and one reference to it. Returns the
/// reference and what it holds. Refused (nothing added) when either is not
/// a surface or they are the same one.
pub fn create(
    document: &mut Document,
    a: Handle,
    b: Handle,
    layer: &str,
    min_length: f64,
) -> Result<(Handle, IntersectionReport), String> {
    let result = compute(document, a, b, min_length)?;
    add(document, a, b, layer, min_length, &result)
}

/// Adds `result`, the intersection of `a` and `b` from [`compute`], as a live
/// intersection on `layer` (see [`create`]).
pub fn add(
    document: &mut Document,
    a: Handle,
    b: Handle,
    layer: &str,
    min_length: f64,
    result: &SurfaceIntersection,
) -> Result<(Handle, IntersectionReport), String> {
    let name = crate::scene::assoc_array::next_anonymous_name(document);
    let record = document.allocate_handle();
    let marker = document.allocate_handle();
    let end = document.allocate_handle();
    let mut block_record = BlockRecord::new(name.clone());
    block_record.handle = record;
    block_record.block_entity_handle = marker;
    block_record.block_end_handle = end;
    block_record.flags.anonymous = true;
    document
        .block_records
        .add(block_record)
        .map_err(|e| e.to_string())?;
    let mut block = Block::new(&name, Vector3::ZERO);
    block.common.handle = marker;
    block.common.owner_handle = record;
    document
        .add_entity(EntityType::Block(block))
        .map_err(|e| e.to_string())?;
    let mut block_end = BlockEnd::new();
    block_end.common.handle = end;
    block_end.common.owner_handle = record;
    document
        .add_entity(EntityType::BlockEnd(block_end))
        .map_err(|e| e.to_string())?;
    fill(document, record, layer, result)?;
    let mut insert = Insert::new(name, Vector3::ZERO);
    insert.common.layer = layer.to_string();
    let handle = document
        .add_entity(EntityType::Insert(insert))
        .map_err(|e| e.to_string())?;
    if let Some(record) = document
        .block_records
        .iter_mut()
        .find(|r| r.handle == record)
    {
        record.insert_handles.push(handle);
    }
    let values = vec![
        XDataValue::String(KIND.into()),
        XDataValue::Handle(a),
        XDataValue::Handle(b),
        XDataValue::Real(min_length),
    ];
    crate::entities::dispatch::set_entity_xdata(
        document,
        handle,
        SURFACE_INTERSECT_APP,
        Some(values),
    );
    Ok((handle, IntersectionReport::of(result)))
}

/// The strings of `result` as 3D polylines in block `record`, on `layer`.
fn fill(
    document: &mut Document,
    record: Handle,
    layer: &str,
    result: &SurfaceIntersection,
) -> Result<(), String> {
    for string in &result.strings {
        let mut polyline = Polyline3D::from_points(string.points.iter().copied().map(drawing_point).collect());
        if string.closed {
            polyline.close();
        }
        polyline.common.owner_handle = record;
        polyline.common.layer = layer.to_string();
        if string.coincident {
            polyline.common.color = Color::Index(COINCIDENT_COLOUR);
        }
        document
            .add_entity(EntityType::Polyline3D(polyline))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The block record a reference draws.
fn record_of(document: &Document, insert: Handle) -> Option<Handle> {
    let Some(EntityType::Insert(insert)) = document.get_entity(insert) else {
        return None;
    };
    document
        .block_records
        .iter()
        .find(|r| r.name == insert.block_name)
        .map(|r| r.handle)
}

/// Works the intersection that reference `insert` keeps out again from its
/// surfaces as they are now, and puts its strings in its block in place of
/// the old ones (on the reference's layer). Refused, the old strings kept,
/// when `insert` is no intersection or a surface is gone.
pub fn update(document: &mut Document, insert: Handle) -> Result<IntersectionReport, String> {
    let entity = document
        .get_entity(insert)
        .ok_or("the intersection is gone")?;
    let link = link_of(entity).ok_or("not a surface intersection")?;
    let layer = entity.common().layer.clone();
    let record = record_of(document, insert).ok_or("the intersection's block is gone")?;
    let result =
        intersection(document, link.a, link.b, link.min_length)?;
    let old: Vec<Handle> = document
        .block_records
        .iter()
        .find(|r| r.handle == record)
        .map(|r| r.entity_handles.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|h| matches!(document.get_entity(*h), Some(EntityType::Polyline3D(_))))
        .collect();
    for handle in old {
        document.remove_entity(handle);
    }
    fill(document, record, &layer, &result)?;
    Ok(IntersectionReport::of(&result))
}

impl crate::scene::Scene {
    /// Work out again every surface intersection whose surfaces are among
    /// `changes`, so it follows them. Returns the references it updated.
    pub fn refresh_surface_intersections(
        &mut self,
        changes: &[(Handle, crate::scene::ChangeKind)],
    ) -> Vec<(Handle, crate::scene::ChangeKind)> {
        if changes.is_empty()
            || !self
                .session
                .document
                .app_ids
                .contains(SURFACE_INTERSECT_APP)
        {
            return Vec::new();
        }
        let changed: rustc_hash::FxHashSet<Handle> = changes
            .iter()
            .filter(|(_, kind)| !matches!(kind, crate::scene::ChangeKind::Removed))
            .map(|(handle, _)| *handle)
            .collect();
        if changed.is_empty() {
            return Vec::new();
        }
        let linked: Vec<Handle> = self
            .session
            .document
            .entities()
            .filter_map(|entity| {
                let link = link_of(entity)?;
                let handle = entity.common().handle;
                (!changed.contains(&handle)
                    && (changed.contains(&link.a) || changed.contains(&link.b)))
                .then_some(handle)
            })
            .collect();
        if linked.is_empty() {
            return Vec::new();
        }
        // The strings are rebuilt outside the entity delta.
        self.session.poison_undo_recording();
        let updated: Vec<(Handle, crate::scene::ChangeKind)> = linked
            .into_iter()
            .filter(|insert| update(&mut self.session.document, *insert).is_ok())
            .map(|insert| (insert, crate::scene::ChangeKind::Modified))
            .collect();
        if !updated.is_empty() {
            self.bump_geometry();
        }
        updated
    }
}
