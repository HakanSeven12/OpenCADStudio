// Explode: what compound objects break into. The EXPLODE and BURST commands
// are in `modules::draw::modify::explode`.
//
// Command:  EXPLODE (X)
//   EXPLODE: Breaks compound objects into their constituent simple entities.
//
// Command:  BURST
//   BURST: EXPLODE for a block reference, but its attribute values stay as
//   text instead of disappearing with the reference.
//
//   Supported:
//     LwPolyline  → Lines (straight segments) + Arcs (bulge segments)
//     Polyline2D  → Lines + Arcs
//     Polyline3D  → Lines
//     Polyline    → Lines
//     Insert      → constituent entities (via document explode_from_document)
//     MLine       → Lines (one run per style element, as drawn)
//     Dimension   → Lines (extension + dimension + arrows) + Text
//     MText       → Text lines
//     Region      → Lines, Arcs, Circles, Ellipses, Splines (from ACIS B-Rep loops or wires)
//     Mesh, polygon mesh, polyface mesh → 3D faces, one per face it draws
//     Hatch       → Lines of its pattern, clipped to the boundary (not solid/gradient)
//     Proxy / application / civil object → what it draws: polylines, SOLIDs, Text
//
//   Unsupported entity types are skipped silently.

use ocs_geom::geom2d::normalize_angle as norm_angle;

use document::entities::EntityCommon;
use document::entities::{
    Arc as ArcEnt, AttributeDefinition, AttributeEntity, Block, BlockEnd, Circle as CircleEnt,
    Dimension, Line as LineEnt, LwPolyline, MLine, Text,
};
use document::entities::{Polyline, Polyline2D};
use document::tables::BlockRecord;
use document::types::Vector3;
use document::{Document, EntityType, Handle};

use crate::entities::attribute::insertion_is_derived;
use crate::entities::transform::WorkingPlane;
use crate::entities::curve::lwpolyline_world_xy;
use glam::DVec3;
pub use crate::entities::annotative::annotative_picture_scale;

// ── Geometry helpers ────────────────────────────────────────────────────────

/// Explode just the polyline family (LwPolyline / Polyline / Polyline2D /
/// Polyline3D) into Line + Arc segments. No document needed — used where a
/// polyline must be treated as its constituent edges (e.g. TRIM boundaries).
/// Returns empty for any other entity type.
pub fn explode_polyline_segments(entity: &EntityType) -> Vec<EntityType> {
    match entity {
        EntityType::LwPolyline(p) => explode_lwpolyline(p),
        EntityType::Polyline2D(p) => explode_polyline2d(p),
        EntityType::Polyline(p) => explode_polyline(p),
        EntityType::Polyline3D(p) => explode_polyline3d(p),
        _ => vec![],
    }
}

/// The codec's pieces of `entity`, each carrying the entity's object data.
fn codec_pieces(entity: &EntityType) -> Vec<EntityType> {
    entity
        .explode()
        .into_iter()
        .map(|mut piece| {
            piece.common_mut().extended_data = entity.common().extended_data.clone();
            piece
        })
        .collect()
}

/// A heavy polyline with the vertices it draws: the frame a spline-fit one
/// keeps is not part of what it shows.
fn without_spline_frame(entity: &EntityType) -> std::borrow::Cow<'_, EntityType> {
    use std::borrow::Cow;
    match entity {
        EntityType::Polyline2D(p) => match crate::entities::polyline::drawn_vertices2d(p) {
            Some(vertices) => {
                Cow::Owned(EntityType::Polyline2D(Box::new(Polyline2D { vertices, ..(**p).clone() })))
            }
            None => Cow::Borrowed(entity),
        },
        EntityType::Polyline3D(p) => {
            let vertices = crate::entities::polyline::drawn_vertices3d(p);
            if vertices.len() == p.vertices.len() {
                return Cow::Borrowed(entity);
            }
            let vertices = vertices.into_iter().cloned().collect();
            Cow::Owned(EntityType::Polyline3D(Box::new(document::entities::Polyline3D {
                vertices,
                ..(**p).clone()
            })))
        }
        _ => Cow::Borrowed(entity),
    }
}

/// The pattern strokes of a level pattern hatch as LINEs (a dot as a POINT)
/// on the hatch plane, exactly as the fill draws them; `None` for a solid or
/// gradient fill, a tilted plane, or a boundary the fill cannot build.
fn explode_pattern_hatch(hatch: &document::entities::Hatch) -> Option<Vec<EntityType>> {
    let level = hatch.normal.x.abs() < 1e-9
        && hatch.normal.y.abs() < 1e-9
        && (hatch.normal.z - 1.0).abs() < 1e-9;
    if hatch.is_solid || hatch.gradient_color.enabled || hatch.pattern.lines.is_empty() || !level {
        return None;
    }
    let model = crate::scene::Scene::hatch_model_from_dxf(hatch, [1.0; 4])?;
    let mut common = hatch.common.clone();
    common.handle = Handle::NULL;
    common.reactors.clear();
    common.xdictionary_handle = None;
    common.graphic_data = None;
    let z = hatch.elevation;
    Some(
        model
            .pattern_segments_for_plot()
            .into_iter()
            .map(|[a, b]| {
                let (start, end) = (Vector3::new(a[0], a[1], z), Vector3::new(b[0], b[1], z));
                if (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-12 {
                    EntityType::Point(document::entities::Point {
                        common: common.clone(),
                        location: start,
                        ..document::entities::Point::new()
                    })
                } else {
                    EntityType::Line(LineEnt { common: common.clone(), start, end, ..LineEnt::new() })
                }
            })
            .collect(),
    )
}

/// Decompose an entity into its constituent simple entities.
/// Returns an empty vec if the entity cannot be exploded.
pub fn explode_entity(entity: &EntityType, document: &Document) -> Vec<EntityType> {
    explode_entity_in_context(entity, document, None)
}

fn explode_entity_in_context(
    entity: &EntityType,
    document: &Document,
    annotation_scale_handle: Option<Handle>,
) -> Vec<EntityType> {
    let contextual = if matches!(entity, EntityType::MultiLeader(_)) {
        crate::scene::annotative::entity_for_annotation_context(
            document,
            entity,
            annotation_scale_handle,
        )
    } else {
        std::borrow::Cow::Borrowed(entity)
    };
    let entity = contextual.as_ref();
    match entity {
        EntityType::Line(line) => {
            let Some(association) =
                document::entities::CenterMarkAssociation::read(&line.common.extended_data)
            else {
                return vec![];
            };
            crate::entities::centermark::mark_segments(&association)
                .into_iter()
                .map(|segment| {
                    let mut common = line.common.clone();
                    common.handle = Handle::NULL;
                    document::entities::CenterMarkAssociation::remove(&mut common.extended_data);
                    EntityType::Line(LineEnt {
                        common,
                        start: Vector3::new(segment[0].x, segment[0].y, segment[0].z),
                        end: Vector3::new(segment[1].x, segment[1].y, segment[1].z),
                        ..LineEnt::new()
                    })
                })
                .collect()
        }
        // The codec's pieces match ours for these (and keep an LWPOLYLINE's
        // own extrusion); the object data rides along as with every piece.
        // A pattern fill explodes into the strokes it draws on screen. The
        // codec nests side-by-side loops whose corners touch as islands of
        // one another and drops their pattern.
        EntityType::Hatch(hatch) => {
            explode_pattern_hatch(hatch).unwrap_or_else(|| codec_pieces(entity))
        }
        EntityType::LwPolyline(_) | EntityType::Polyline2D(_) | EntityType::Polyline3D(_) => {
            codec_pieces(&without_spline_frame(entity))
        }
        EntityType::Polyline(p) => explode_polyline(p),
        // A MINSERT expands to one copy of the block per cell; leave arrays
        // too large to materialize intact instead of exhausting memory.
        EntityType::Insert(ins)
            if !crate::scene::assoc_array::array_items_within_limit(&[
                ins.row_count as u64,
                ins.column_count as u64,
            ]) =>
        {
            vec![]
        }
        // The codec's explode_from_document refuses a MINSERT; expand it cell
        // by cell from the block's entities instead.
        EntityType::Insert(ins) => {
            let members = ins.block_entities_from_document(document).unwrap_or_default();
            let members = open_skewed_references(ins, members, document, annotation_scale_handle);
            let mirrored = ins.x_scale() * ins.y_scale() < 0.0;
            let by_landing = match mirrored {
                true => labels_by_their_landing(&members, document),
                false => Vec::new(),
            };
            let mut pieces = crate::entities::transform::explode_insert(document, ins, members);
            settle_mirrored_labels(&by_landing, &mut pieces, document);
            let pieces = pieces
                .into_iter()
                .filter(|entity| {
                    !crate::entities::construction::is_construction(entity.common())
                })
                .map(normalize_insert_entity)
                .map(|mut piece| {
                    // Its text is the one in the block, which is not this leader's.
                    if let EntityType::Leader(leader) = &mut piece {
                        leader.annotation_handle = Handle::NULL;
                    }
                    piece
                });
            // An associative array explodes into copies of its source
            // objects, not into one reference per item.
            let source = crate::scene::assoc_array::array_of_insert(document, ins.common.handle)
                .and_then(|array| {
                    document
                        .block_records
                        .iter()
                        .find(|record| record.handle == array.source_block)
                        .map(|record| record.name.clone())
                });
            match source {
                Some(source) => pieces
                    .flat_map(|piece| match &piece {
                        EntityType::Insert(item)
                            if item.block_name.eq_ignore_ascii_case(&source) =>
                        {
                            explode_entity_in_context(&piece, document, annotation_scale_handle)
                        }
                        _ => vec![piece],
                    })
                    .collect(),
                None => pieces.collect(),
            }
        }
        EntityType::MLine(ml) => explode_mline(ml, document),
        EntityType::Dimension(dim) => explode_dimension(dim, document),
        EntityType::Leader(leader) => explode_leader(leader, document),
        EntityType::MultiLeader(leader) => {
            explode_multileader(leader, document, leader.context.scale_factor as f32)
        }
        EntityType::MText(t) => crate::entities::mtext::explode_mtext(t, document),
        EntityType::Table(table) => explode_table(table, document, annotation_scale_handle),
        EntityType::Region(region) => explode_region(region),
        EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_) => {
            explode_mesh(entity)
        }
        EntityType::Unknown(_) | EntityType::Extended(_) => {
            match crate::entities::arch::plan_block(entity, document) {
                Some(insert) => explode_entity_in_context(
                    &EntityType::Insert(Box::new(insert)),
                    document,
                    annotation_scale_handle,
                ),
                None => explode_proxy(entity, document),
            }
        }
        _ => vec![],
    }
}

// ── Table explode ──────────────────────────────────────────────────────────

/// The lines, texts and fills a table shows. A table drawn by its picture block
/// gives the objects of that block. One without a picture, as after an edit, gets
/// one from its cells first, and the blocks its cells hold as references.
fn explode_table(
    table: &document::entities::Table,
    document: &Document,
    annotation_scale_handle: Option<Handle>,
) -> Vec<EntityType> {
    let picture = |document: &Document, handle: Option<Handle>| {
        let record = document.block_records.iter().find(|record| Some(record.handle) == handle)?;
        // It holds the table already turned, relative to the insertion point.
        let mut insert = document::entities::Insert::new(record.name.clone(), table.insertion_point);
        insert.common = table.common.clone();
        insert.common.handle = Handle::NULL;
        let mut pieces = explode_entity_in_context(
            &EntityType::Insert(Box::new(insert)),
            document,
            annotation_scale_handle,
        );
        // The picture marks its base point with a line nobody sees.
        pieces.retain(|piece| !piece.common().invisible);
        (!pieces.is_empty()).then_some(pieces)
    };
    if let Some(pieces) = picture(document, table.block_record_handle) {
        return pieces;
    }
    let mut drawn = document.clone();
    if drawn.build_table_block(table.common.handle, Vec::new()).is_none() {
        return Vec::new();
    }
    let record = match drawn.get_entity(table.common.handle) {
        Some(EntityType::Table(table)) => table.block_record_handle.or_else(|| {
            drawn.block_records.get(&table.block_name).map(|record| record.handle)
        }),
        _ => None,
    };
    let mut pieces = picture(&drawn, record).unwrap_or_default();
    pieces.extend(
        crate::entities::table::block_cell_inserts(table, document, 1.0)
            .into_iter()
            .map(|insert| normalize_insert_entity(EntityType::Insert(Box::new(insert)))),
    );
    pieces
}

// ── Mesh explode ───────────────────────────────────────────────────────────

/// The faces a mesh draws, as 3D faces: a smoothed mesh gives those of its
/// smoothed shape. A polyface mesh keeps its face colours and hidden edges,
/// and its faces of one or two vertices become points and lines.
fn explode_mesh(entity: &EntityType) -> Vec<EntityType> {
    use crate::entities::mesh::{display_mesh, mesh_polygons};
    use document::entities::Point;

    let mut common = entity.common().clone();
    common.handle = Handle::NULL;
    common.reactors.clear();
    common.xdictionary_handle = None;
    common.graphic_data = None;

    if let EntityType::PolyfaceMesh(mesh) = entity {
        return mesh
            .faces
            .iter()
            .filter_map(|face| {
                let indices = [face.index1, face.index2, face.index3, face.index4];
                let corners: Vec<(Vector3, bool)> = indices
                    .into_iter()
                    .filter(|&index| index != 0)
                    .map(|index| {
                        let vertex = mesh.vertices.get(index.unsigned_abs() as usize - 1)?;
                        Some((vertex.location, index < 0))
                    })
                    .collect::<Option<_>>()?;
                let mut common = common.clone();
                if let Some(color) = face.color {
                    common.color = color;
                }
                match corners.as_slice() {
                    [] => None,
                    [(at, _)] => Some(EntityType::Point(Point {
                        common,
                        location: *at,
                        ..Point::new()
                    })),
                    [(start, _), (end, _)] => Some(EntityType::Line(LineEnt {
                        common,
                        start: *start,
                        end: *end,
                        ..LineEnt::new()
                    })),
                    _ => {
                        let points: Vec<Vector3> = corners.iter().map(|corner| corner.0).collect();
                        let hidden: Vec<bool> = corners.iter().map(|corner| corner.1).collect();
                        Some(face_3d(&common, &points, &hidden))
                    }
                }
            })
            .collect();
    }

    let polygons = match entity {
        EntityType::Mesh(mesh) => {
            let drawn = display_mesh(mesh);
            Some((drawn.vertices, drawn.faces))
        }
        _ => mesh_polygons(entity),
    };
    let Some((vertices, faces)) = polygons else {
        return vec![];
    };
    let mut pieces = Vec::with_capacity(faces.len());
    for face in &faces {
        let Some(corners) = face
            .iter()
            .map(|&index| vertices.get(index).copied())
            .collect::<Option<Vec<[f64; 3]>>>()
        else {
            continue;
        };
        let point = |k: usize| Vector3::new(corners[k][0], corners[k][1], corners[k][2]);
        match corners.len() {
            0..=2 => {}
            3 | 4 => {
                let points: Vec<Vector3> = (0..corners.len()).map(point).collect();
                pieces.push(face_3d(&common, &points, &[false; 4]));
            }
            // More corners than a 3D face has: triangles, with the edges the
            // mesh does not have hidden.
            n => {
                for triangle in crate::entities::mesh::triangulate_planar_indices(&corners) {
                    let hidden = [0, 1, 2].map(|k| {
                        let (a, b) = (triangle[k], triangle[(k + 1) % 3]);
                        (a + 1) % n != b && (b + 1) % n != a
                    });
                    pieces.push(face_3d(&common, &triangle.map(point), &hidden));
                }
            }
        }
    }
    pieces
}

/// A 3D face of three or four corners; `hidden[k]` is the edge that leaves
/// corner `k`.
fn face_3d(common: &EntityCommon, corners: &[Vector3], hidden: &[bool]) -> EntityType {
    use document::entities::{Face3D, InvisibleEdgeFlags};
    let triangle = corners.len() == 3;
    let fourth = if triangle { corners[2] } else { corners[3] };
    let mut face = Face3D::new(corners[0], corners[1], corners[2], fourth);
    face.common = common.clone();
    // The third edge of a triangle has no length; the one back to the first
    // corner is the fourth.
    let edges = if triangle { [0, 1, 3, 3] } else { [0, 1, 2, 3] };
    let bits = (0..corners.len())
        .filter(|&k| hidden[k])
        .fold(0u8, |bits, k| bits | 1 << edges[k]);
    face.invisible_edges = InvisibleEdgeFlags::from_bits(bits);
    EntityType::Face3D(Box::new(face))
}

// ── Proxy / application object explode ─────────────────────────────────────

/// A proxy, application or civil object explodes into what it draws: its
/// polylines, filled areas (as SOLIDs) and single-line texts, each on the
/// layer, colour, linetype and lineweight its preview names; ByBlock traits
/// take the object's own.
fn explode_proxy(entity: &EntityType, document: &Document) -> Vec<EntityType> {
    use crate::entities::proxy_graphics::{LT_BYBLOCK, LT_BYLAYER, ProxyColor, ProxyStyle};
    let Some(dec) = crate::scene::convert::tess::proxy_preview(document, entity) else {
        return vec![];
    };
    let own = entity.common();
    let common = |style: &ProxyStyle| {
        let mut common = own.clone();
        common.handle = Handle::NULL;
        common.owner_handle = Handle::NULL;
        common.xdictionary_handle = None;
        common.reactors.clear();
        common.graphic_data = None;
        common.extended_data = Default::default();
        if let Some(layer) = style.layer.and_then(|i| document.layers.iter().nth(i as usize)) {
            common.layer = layer.name.clone();
            common.layer_handle = None;
        }
        match style.color {
            ProxyColor::ByBlock => {}
            ProxyColor::ByLayer => common.color = document::types::Color::ByLayer,
            ProxyColor::Aci(aci) => common.color = document::types::Color::Index(aci),
            ProxyColor::Rgb(r, g, b) => common.color = document::types::Color::Rgb { r, g, b },
        }
        let linetype = match style.linetype {
            LT_BYBLOCK => None,
            LT_BYLAYER => Some("ByLayer".to_string()),
            index => document
                .line_types
                .iter()
                .filter(|lt| {
                    !lt.name.eq_ignore_ascii_case("ByLayer")
                        && !lt.name.eq_ignore_ascii_case("ByBlock")
                })
                .nth(index as usize)
                .map(|lt| lt.name.clone()),
        };
        if let Some(linetype) = linetype {
            common.linetype = linetype;
            common.linetype_handle = None;
        }
        match style.lineweight {
            w if w >= 0 => common.line_weight = document::types::LineWeight::Value(w),
            -1 if style.layer.is_some() => common.line_weight = document::types::LineWeight::ByLayer,
            _ => {}
        }
        common
    };
    let point = |p: &[f64; 3]| Vector3::new(p[0], p[1], p[2]);
    let mut pieces = Vec::new();
    for polyline in &dec.polylines {
        let mut points: Vec<Vector3> = polyline.points.iter().map(point).collect();
        points.dedup_by(|a, b| a.distance(b) <= 1e-12);
        let closed = points.len() > 2 && points[0].distance(points.last().unwrap()) <= 1e-12;
        if closed {
            points.pop();
        }
        let common = common(&polyline.style);
        match points.as_slice() {
            [] | [_] => {}
            [start, end] => pieces.push(EntityType::Line(LineEnt {
                common,
                start: *start,
                end: *end,
                ..LineEnt::new()
            })),
            _ if points.iter().all(|p| (p.z - points[0].z).abs() <= 1e-9) => {
                let mut lw = LwPolyline::new();
                lw.common = common;
                lw.elevation = points[0].z;
                lw.vertices = points
                    .iter()
                    .map(|p| document::entities::LwVertex::new(document::types::Vector2::new(p.x, p.y)))
                    .collect();
                lw.is_closed = closed;
                pieces.push(EntityType::LwPolyline(lw));
            }
            _ => {
                let mut p3 = document::entities::Polyline3D::from_points(points);
                p3.common = common;
                if closed {
                    p3.close();
                }
                pieces.push(EntityType::Polyline3D(Box::new(p3)));
            }
        }
    }
    for fill in &dec.fills {
        let common = common(&fill.style);
        for tri in fill.tris.chunks_exact(3) {
            let mut solid =
                document::entities::Solid::triangle(point(&tri[0]), point(&tri[1]), point(&tri[2]));
            solid.common = common.clone();
            pieces.push(EntityType::Solid(Box::new(solid)));
        }
    }
    for label in &dec.texts {
        use document::entities::{TextHorizontalAlignment as H, TextVerticalAlignment as V};
        let mut text = Text::new();
        text.common = common(&label.style);
        text.value = label.text.clone();
        text.height = label.height;
        text.rotation = label.rotation;
        text.width_factor = label.width_factor;
        text.oblique_angle = label.oblique;
        text.insertion_point = point(&label.position);
        text.horizontal_alignment = match label.align[0] {
            a if a >= 0.75 => H::Right,
            a if a >= 0.25 => H::Center,
            _ => H::Left,
        };
        text.vertical_alignment = match label.align[1] {
            a if a >= 0.75 => V::Top,
            a if a >= 0.25 => V::Middle,
            _ => V::Baseline,
        };
        if text.horizontal_alignment != H::Left || text.vertical_alignment != V::Baseline {
            text.alignment_point = Some(text.insertion_point);
        }
        pieces.push(EntityType::Text(Box::new(text)));
    }
    pieces
}

/// Explode every entity; one piece list per input, input order preserved,
/// empty lists kept. Used by benchmarks and regression tests.
pub fn explode_batch(items: &[(Handle, &EntityType)], doc: &Document) -> Vec<Vec<EntityType>> {
    items.iter().map(|(_, e)| explode_entity(e, doc)).collect()
}

/// Plan the EXPLODE command for an already lock-filtered selection:
/// order-preserving, empty pieces dropped (matching the command arm).
pub fn plan_explode(
    selected: &[(Handle, &EntityType)],
    doc: &Document,
) -> Vec<(Handle, Vec<EntityType>)> {
    plan_explode_in_context(selected, doc, None)
}

/// Bake multileaders from their context for the given annotation scale, at that
/// context's stored sizes (they are not rescaled to the current scale).
pub fn plan_explode_in_context(
    selected: &[(Handle, &EntityType)],
    doc: &Document,
    annotation_scale_handle: Option<Handle>,
) -> Vec<(Handle, Vec<EntityType>)> {
    selected
        .iter()
        .filter_map(|(handle, entity)| {
            let pieces = explode_entity_in_context(entity, doc, annotation_scale_handle);
            if pieces.is_empty() {
                None
            } else {
                Some((*handle, pieces))
            }
        })
        .collect()
}

/// Plan BURST: EXPLODE the selection, but a block reference's attribute
/// values become text instead of disappearing with the reference.
pub fn plan_burst(
    selected: &[(Handle, &EntityType)],
    doc: &Document,
) -> Vec<(Handle, Vec<EntityType>)> {
    selected
        .iter()
        .filter_map(|(handle, entity)| {
            let pieces = explode_entity(entity, doc);
            if pieces.is_empty() {
                return None;
            }
            let pieces = match entity {
                EntityType::Insert(insert) => burst_block_attributes(insert, pieces),
                _ => pieces,
            };
            Some((*handle, pieces))
        })
        .collect()
}

/// Replace a block reference's attribute definitions and values with text.
fn burst_block_attributes(
    insert: &document::entities::Insert,
    pieces: Vec<EntityType>,
) -> Vec<EntityType> {
    let mut out: Vec<EntityType> = pieces
        .into_iter()
        .filter_map(|piece| match piece {
            // A constant definition draws its own value, so it becomes text.
            // A variable definition is drawn by the reference's attribute
            // instances below, not by its (unused) default value.
            EntityType::AttributeDefinition(definition) if definition.flags.constant => {
                attribute_definition_as_text(insert, &definition)
            }
            EntityType::AttributeDefinition(_) => None,
            other => Some(other),
        })
        .collect();
    out.extend(
        insert
            .attributes
            .iter()
            .map(|attribute| attribute_as_text(insert, attribute)),
    );
    out
}

/// A detached text holding one attribute value. A multi-line attribute keeps
/// its embedded MTEXT payload so every line survives.
fn attribute_as_text(
    insert: &document::entities::Insert,
    attribute: &AttributeEntity,
) -> EntityType {
    if attribute.is_multiline {
        if let Some(mtext) = &attribute.embedded_mtext {
            let mut text = (**mtext).clone();
            text.common = attribute.common.clone();
            finish_attribute_common(insert, &mut text.common);
            return EntityType::MText(Box::new(text));
        }
    }
    let mut text = Text::new();
    text.common = attribute.common.clone();
    finish_attribute_common(insert, &mut text.common);
    text.value = attribute.value.clone();
    text.insertion_point = attribute.insertion_point;
    text.alignment_point = justified_alignment(
        attribute.horizontal_alignment,
        attribute.vertical_alignment,
        attribute.alignment_point,
    );
    text.height = attribute.height;
    text.rotation = attribute.rotation;
    text.width_factor = attribute.width_factor;
    text.oblique_angle = attribute.oblique_angle;
    text.style = attribute.text_style.clone();
    text.horizontal_alignment = text_horizontal_alignment(attribute.horizontal_alignment);
    text.vertical_alignment = text_vertical_alignment(attribute.vertical_alignment);
    text.normal = attribute.normal;
    text.generation_flags = attribute.text_generation_flags;
    EntityType::Text(Box::new(text))
}

/// A constant attribute definition's default value as text. The definition
/// piece has already been moved into the reference's plane by EXPLODE.
fn attribute_definition_as_text(
    insert: &document::entities::Insert,
    definition: &AttributeDefinition,
) -> Option<EntityType> {
    if definition.is_multiline {
        if let Some(mtext) = &definition.embedded_mtext {
            let mut text = (**mtext).clone();
            text.common = definition.common.clone();
            finish_attribute_common(insert, &mut text.common);
            return Some(EntityType::MText(Box::new(text)));
        }
    }
    let mut text = Text::new();
    text.common = definition.common.clone();
    finish_attribute_common(insert, &mut text.common);
    text.value = definition.default_value.clone();
    // A justified definition starts where its tag does; saving works out the
    // start of the value.
    let (h, v) = (
        definition.horizontal_alignment,
        definition.vertical_alignment,
    );
    text.insertion_point = if insertion_is_derived(h, v, false) {
        definition.alignment_point
    } else {
        definition.insertion_point
    };
    text.alignment_point = justified_alignment(h, v, definition.alignment_point);
    text.height = definition.height;
    text.rotation = definition.rotation;
    text.width_factor = definition.width_factor;
    text.oblique_angle = definition.oblique_angle;
    text.style = definition.text_style.clone();
    text.horizontal_alignment = text_horizontal_alignment(definition.horizontal_alignment);
    text.vertical_alignment = text_vertical_alignment(definition.vertical_alignment);
    text.normal = definition.normal;
    text.generation_flags = definition.text_generation_flags;
    Some(EntityType::Text(Box::new(text)))
}

/// The block reference owns the attribute, so its layer/colour inheritance has
/// to be resolved before the text stands on its own.
fn finish_attribute_common(insert: &document::entities::Insert, common: &mut EntityCommon) {
    if common.layer == "0" {
        common.layer = insert.common.layer.clone();
        common.layer_handle = insert.common.layer_handle;
    }
    if common.color == document::types::Color::ByBlock {
        common.color = insert.common.color;
        common.color_name = insert.common.color_name.clone();
        common.color_book_handle = insert.common.color_book_handle;
    }
    if common.line_weight == document::types::LineWeight::ByBlock {
        common.line_weight = insert.common.line_weight;
    }
    if common.transparency.is_by_block() {
        common.transparency = insert.common.transparency;
    }
    if common.linetype.eq_ignore_ascii_case("byblock") {
        common.linetype = insert.common.linetype.clone();
        common.linetype_handle = insert.common.linetype_handle;
    }
    common.handle = Handle::NULL;
    common.owner_handle = Handle::NULL;
    common.xdictionary_handle = None;
    common.reactors.clear();
}

fn justified_alignment(
    horizontal: document::entities::attribute_definition::HorizontalAlignment,
    vertical: document::entities::attribute_definition::VerticalAlignment,
    point: Vector3,
) -> Option<Vector3> {
    use document::entities::attribute_definition::{HorizontalAlignment, VerticalAlignment};
    (horizontal != HorizontalAlignment::Left || vertical != VerticalAlignment::Baseline)
        .then_some(point)
}

fn text_horizontal_alignment(
    alignment: document::entities::attribute_definition::HorizontalAlignment,
) -> document::entities::TextHorizontalAlignment {
    use document::entities::attribute_definition::HorizontalAlignment as A;
    use document::entities::TextHorizontalAlignment as T;
    match alignment {
        A::Left => T::Left,
        A::Center => T::Center,
        A::Right => T::Right,
        A::Aligned => T::Aligned,
        A::Middle => T::Middle,
        A::Fit => T::Fit,
    }
}

fn text_vertical_alignment(
    alignment: document::entities::attribute_definition::VerticalAlignment,
) -> document::entities::TextVerticalAlignment {
    use document::entities::attribute_definition::VerticalAlignment as A;
    use document::entities::TextVerticalAlignment as T;
    match alignment {
        A::Baseline => T::Baseline,
        A::Bottom => T::Bottom,
        A::Middle => T::Middle,
        A::Top => T::Top,
    }
}

/// Apply precomputed EXPLODE replacements, erasing only sources with pieces.
/// Linked annotations or leaders without their own replacements stay intact.
/// Returns the number of exploded sources.
pub fn apply_explode_replacements(
    scene: &mut crate::scene::Scene,
    replacements: Vec<(Handle, Vec<EntityType>)>,
) -> usize {
    let exploded = replacements.len();
    let handles: Vec<Handle> = replacements.iter().map(|(h, _)| *h).collect();
    let links = dynamic_member_links(&scene.session.document, &handles);
    let members: Vec<((Vec<EntityType>, usize), usize)> = replacements
        .iter()
        .map(|(handle, pieces)| (linked_members(&scene.session.document, *handle), pieces.len()))
        .collect();
    scene.erase_entities_exact(&handles);
    // One geometry bump for every piece: a bump each overflowed the change
    // journal past 256 pieces and rebuilt every derived cache in full.
    let pieces: Vec<EntityType> = replacements.into_iter().flat_map(|(_, pieces)| pieces).collect();
    let added = scene.add_entities(pieces);
    if !links.is_empty() {
        relink_dynamic_pieces(&mut scene.session.document, &added, &links);
    }
    let mut rest = added.as_slice();
    for ((members, copies), count) in members {
        let (pieces, after) = rest.split_at(count.min(rest.len()));
        if !members.is_empty() {
            relink_block_pieces(scene, &members, copies, pieces);
        }
        rest = after;
    }
    exploded
}

/// The members of the block a reference shows, when some of them go by others: a
/// leader by its text, an associative hatch by its boundary. With how many copies of
/// them the reference shows.
fn linked_members(document: &Document, source: Handle) -> (Vec<EntityType>, usize) {
    let Some(EntityType::Insert(insert)) = document.get_entity(source) else {
        return (Vec::new(), 0);
    };
    let members: Vec<EntityType> = insert
        .block_entities_from_document(document)
        .unwrap_or_default()
        .into_iter()
        .filter(|member| !crate::entities::construction::is_construction(member.common()))
        .collect();
    let linked = members.iter().any(|member| match member {
        EntityType::Leader(leader) => !leader.annotation_handle.is_null(),
        EntityType::Hatch(hatch) => hatch.is_associative,
        _ => false,
    });
    let copies = insert.row_count.max(1) as usize * insert.column_count.max(1) as usize;
    (if linked { members } else { Vec::new() }, copies)
}

/// The pieces of a block go with one another as the members did, never with the
/// members themselves: erasing a piece would take objects out of the definition.
/// The pieces come copy by copy, those of one kind in the order of the members; a
/// kind that did not come out one for one is left on its own.
fn relink_block_pieces(
    scene: &mut crate::scene::Scene,
    members: &[EntityType],
    copies: usize,
    pieces: &[Handle],
) {
    use std::mem::discriminant;
    let document = &scene.session.document;
    let landed: Vec<(Handle, &EntityType)> = pieces
        .iter()
        .filter_map(|&piece| document.get_entity(piece).map(|entity| (piece, entity)))
        .collect();
    let mut maps = vec![rustc_hash::FxHashMap::<Handle, Handle>::default(); copies];
    let mut alone = Vec::new();
    for member in members {
        let kind = discriminant(member);
        let sources: Vec<Handle> = members
            .iter()
            .filter(|other| discriminant(*other) == kind)
            .map(|other| other.common().handle)
            .collect();
        // Once for each kind.
        if sources[0] != member.common().handle {
            continue;
        }
        let landed: Vec<Handle> = landed
            .iter()
            .filter(|(_, entity)| discriminant(*entity) == kind)
            .map(|(piece, _)| *piece)
            .collect();
        if landed.len() != sources.len() * copies {
            alone.extend(landed);
            continue;
        }
        for (map, landed) in maps.iter_mut().zip(landed.chunks(sources.len())) {
            map.extend(sources.iter().copied().zip(landed.iter().copied()));
        }
    }
    // Tied to nothing it knows, a hatch lets go of the boundary in the block.
    maps.extend(alone.into_iter().map(|piece| [(piece, piece)].into_iter().collect()));
    for map in &maps {
        scene.copy_hatch_associations(map);
        for member in members {
            let EntityType::Leader(leader) = member else { continue };
            if let (Some(&leader), Some(&text)) =
                (map.get(&leader.common.handle), map.get(&leader.annotation_handle))
            {
                scene.link_leader_annotation(leader, text);
            }
        }
    }
}

/// The graphs of the dynamic references nested in the exploded block
/// references, by the evaluated block they show: a piece showing the same
/// block takes a copy, so it stays dynamic (#4801).
fn dynamic_member_links(
    document: &Document,
    sources: &[Handle],
) -> Vec<(String, crate::scene::clipboard::ClipExtObjects)> {
    let mut links: Vec<(String, crate::scene::clipboard::ClipExtObjects)> = Vec::new();
    for source in sources {
        let Some(EntityType::Insert(insert)) = document.get_entity(*source) else {
            continue;
        };
        let Some(record) = document.block_records.get(&insert.block_name) else {
            continue;
        };
        for member in crate::scene::block_authoring::members(document, record.handle) {
            let Some(EntityType::Insert(nested)) = document.get_entity(member) else {
                continue;
            };
            if nested.common.xdictionary_handle.is_none()
                || links.iter().any(|(name, _)| name.eq_ignore_ascii_case(&nested.block_name))
            {
                continue;
            }
            let own = document.block_records.get(&nested.block_name).map(|r| r.handle);
            if document.dynamic_definition_for_insert(member) == own {
                continue;
            }
            let captured = crate::scene::clipboard::ClipboardDeps::capture_extension_objects(
                document,
                &[EntityType::Insert(nested.clone())],
            );
            if let Some(capture) = captured.into_iter().find(|c| c.attribute_index.is_none()) {
                links.push((nested.block_name.clone(), capture));
            }
        }
    }
    links
}

fn relink_dynamic_pieces(
    document: &mut Document,
    pieces: &[Handle],
    links: &[(String, crate::scene::clipboard::ClipExtObjects)],
) {
    for &piece in pieces {
        let Some(EntityType::Insert(insert)) = document.get_entity(piece) else {
            continue;
        };
        let Some((_, capture)) = links
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&insert.block_name))
        else {
            continue;
        };
        let root = crate::scene::clipboard::kernel::recreate_ext_subtree(
            document,
            capture,
            Some(piece),
            &Default::default(),
        );
        if let (Some(root), Some(entity)) = (root, document.get_entity_mut(piece)) {
            entity.common_mut().xdictionary_handle = Some(root);
        }
    }
}

fn explode_leader(leader: &document::entities::Leader, doc: &Document) -> Vec<EntityType> {
    use crate::entities::dim_override as dov;
    use crate::scene::convert::leader_tess::LeaderTess;
    let style = doc.dim_styles.iter().find(|s| {
        s.name.eq_ignore_ascii_case(&leader.dimension_style)
            || (leader.dimension_style.trim().is_empty() && s.name.eq_ignore_ascii_case("Standard"))
    });
    let xd = &leader.common.extended_data;
    let clr = dov::int(xd, dov::DIMCLRD)
        .or_else(|| style.map(|s| s.dimclrd))
        .unwrap_or(0);
    // Match LeaderTess: only a concrete per-object DIMLWD changes the weight.
    let lw = dov::int(xd, dov::DIMLWD).unwrap_or(-1);
    let mut common = dim_common(&leader.common, clr, lw);
    common.owner_handle = Handle::NULL;
    common.reactors.clear();
    // Reuse the live path (including spline leaders), hook and all arrow kinds.
    // An annotative leader is baked at the scale it is drawn at.
    let scale = if crate::entities::annotative::object_is_annotative(doc, &leader.common) {
        crate::entities::annotative::annotative_object_scale(leader.common.handle, doc) as f32
    } else {
        1.0
    };
    let wires = crate::display::dim_geom::with_lines_to_tip(|| {
        leader.tessellate(doc, Handle::NULL, false, [1.0; 4], 1.0, scale)
    });
    // After the leader come the members of its arrow block that keep a
    // colour of their own.
    let mut out = Vec::new();
    for wire in &wires {
        let mut common = common.clone();
        if let Some(own) = wire.element_color {
            common = in_own_colour(&common, own);
        }
        out.extend(explode_leader_wire(wire, common, Default::default()));
    }
    out
}

/// `common` in a colour that a member of an arrow block has of its own.
fn in_own_colour(common: &EntityCommon, colour: document::types::Color) -> EntityCommon {
    let mut common = common.clone();
    common.color = colour;
    common.color_name = None;
    common.color_book_handle = None;
    common
}

fn explode_multileader(
    ml: &document::entities::MultiLeader,
    doc: &Document,
    anno_scale: f32,
) -> Vec<EntityType> {
    use crate::entities::multileader::{block_content_insert, reading_axes};
    use crate::entities::multileader_plane::{coordinates_of, vector};
    use crate::entities::multileader_text::LeaderText;
    use crate::scene::convert::multileader_tess::MultiLeaderTess;
    use document::entities::{mtext::{AttachmentPoint, DrawingDirection}, LeaderContentType};
    // Match color_or_inherit: ByLayer/ByBlock inherit the host's colour.
    let common_for = |color: document::types::Color| {
        let mut common = dim_common(&ml.common, 0, -1);
        common.owner_handle = Handle::NULL;
        common.reactors.clear();
        for marker in ["AcadAnnotative", "AcAnnoPO", "AcAnnotativeData"] {
            common.extended_data.remove_record(marker);
        }
        if color.rgb().is_some() {
            common.color = color;
            common.color_name = None;
            common.color_book_handle = None;
        }
        common
    };
    // The frame has the colour and the weight of the leader, but the linetype
    // of the multileader (measured).
    let mut frame_common = common_for(ml.line_color);
    if let document::types::LineWeight::Value(v) = ml.line_weight {
        if v >= 0 {
            frame_common.line_weight = ml.line_weight;
        }
    }
    let common = with_dim_linetype(
        frame_common.clone(),
        doc,
        ml.line_type_handle.unwrap_or(Handle::NULL),
    );
    // Render only leader geometry, the first wire: keep text as MTEXT and
    // blocks as INSERTs. A landing may run on to a text, so that stays.
    // Keep path segments even when they coincide with a filled arrow's outline.
    let plane = coordinates_of(ml);
    let mut geometry = ml.clone();
    if ml.content_type != LeaderContentType::MText {
        // Without its block it goes by the plane of its leaders.
        geometry.content_type = LeaderContentType::None;
        geometry.context.base_direction = vector(plane.x);
        geometry.context.base_vertical = vector(plane.y);
    }
    geometry.context.arrowhead_size = 0.0;
    let tessellate = |geometry: &document::entities::MultiLeader| {
        crate::display::dim_geom::with_lines_to_tip(|| {
            geometry.tessellate(
                doc,
                Handle::NULL,
                false,
                [1.0; 4],
                1.0,
                anno_scale,
                None,
                None,
                None,
                None,
                None,
                [0.0; 4],
                1.0,
                // Exploded pieces carry no colour, so no fading applies.
                Default::default(),
            )
        })
    };
    let models = tessellate(&geometry);
    let mut pieces = models
        .first()
        .map(|model| explode_leader_wire(model, common.clone(), plane))
        .unwrap_or_default();
    // The arrowheads: the leader drawn again with them, less the runs the
    // first pass already drew. A leader of type None draws neither, so only
    // its content explodes.
    geometry.context.arrowhead_size = ml.context.arrowhead_size;
    let with_arrows = tessellate(&geometry);
    for wire in &with_arrows {
        if let Some(own) = wire.element_color {
            pieces.extend(explode_leader_wire(wire, in_own_colour(&common, own), plane));
        }
    }
    let arrows = with_arrows.into_iter().next();
    if let (Some(path), Some(mut model)) = (models.first(), arrows) {
        type Run = Vec<([f32; 3], [f32; 3])>;
        let runs = |points: &[[f32; 3]], low: &crate::display::point_residuals::PointResiduals| -> Vec<Run> {
            let mut out: Vec<Vec<_>> = vec![Vec::new()];
            for (i, p) in points.iter().enumerate() {
                if p[0].is_nan() {
                    out.push(Vec::new());
                } else {
                    let l = low.get(i).unwrap_or([0.0; 3]);
                    out.last_mut().unwrap().push((*p, l));
                }
            }
            out.retain(|run| !run.is_empty());
            out
        };
        let drawn = runs(&path.points, &path.points_low);
        let nan = [f32::NAN; 3];
        let (mut points, mut points_low) = (Vec::new(), Vec::new());
        // Each kept run follows a NaN, so the splitter treats every one as an
        // arrow and leaves the edges its SOLID owns to the SOLID.
        for run in runs(&model.points, &model.points_low) {
            if drawn.contains(&run) {
                continue;
            }
            points.push(nan);
            points_low.push([0.0; 3]);
            for (p, l) in run {
                points.push(p);
                points_low.push(l);
            }
        }
        model.points = points.into();
        model.points_low = points_low.into();
        pieces.extend(explode_leader_wire(&model, common.clone(), plane));
    }
    let ctx = &ml.context;
    if let Some(shown) = LeaderText::shown(ml, doc, f64::from(anno_scale)) {
        let placed = shown.placed();
        let [x, y, elevation] = placed.insertion;
        let in_the_drawing = |point| {
            let at = placed.in_the_drawing(point);
            Vector3::new(at.x, at.y, at.z)
        };
        let mut text =
            document::entities::MText::with_value(&ctx.text_string, in_the_drawing([x, y]));
        text.common = common_for(ctx.text_color);
        text.height = shown.height;
        text.rectangle_width = ctx.text_width * shown.scale;
        text.rotation = placed.rotation;
        if !plane.is_identity() {
            let [reading, _] = reading_axes(ml);
            text.rotation = reading.y.atan2(reading.x);
            text.dwg_x_direction = Some(reading);
        }
        text.attachment_point = AttachmentPoint::from(ctx.text_attachment_point as i16);
        if ctx.column_type != 0 {
            let columns = &mut text.column_data;
            columns.column_type = ctx.column_type;
            columns.column_count = ctx.column_sizes.len().max(1) as i32;
            columns.flow_reversed = ctx.column_flow_reversed;
            columns.auto_height = ctx.text_height_automatic;
            columns.width = ctx.column_width * shown.scale;
            columns.gutter = ctx.column_gutter * shown.scale;
            columns.heights = ctx.column_sizes.iter().map(|h| h * shown.scale).collect();
            text.rectangle_height = Some(ctx.text_boundary_height * shown.scale);
        }
        text.style = ctx
            .text_style_handle
            .and_then(|h| doc.text_styles.iter().find(|s| s.handle == h))
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "STANDARD".into());
        text.normal = ctx.text_normal;
        text.line_spacing_factor = ctx.line_spacing_factor;
        text.line_spacing_style = ctx.line_spacing_style;
        text.drawing_direction = match ctx.text_flow_direction {
            document::entities::FlowDirectionType::Vertical => DrawingDirection::TopToBottom,
            document::entities::FlowDirectionType::ByStyle => DrawingDirection::ByStyle,
            _ => DrawingDirection::LeftToRight,
        };
        // The line the leader carries on under the text.
        if let Some(rule) = placed.rule {
            let [from, to] = rule.map(in_the_drawing);
            let mut line = document::entities::Line::from_points(from, to);
            line.common = common;
            pieces.push(EntityType::Line(line));
        }
        // The frame explodes into its own polyline: the text box grown by the landing gap.
        if ml.text_frame {
            let mut frame = LwPolyline::new();
            frame.common = frame_common;
            let [a, b, c, d] = placed.corners(placed.layout.block, shown.landing_gap());
            frame.vertices = [d, c, b, a, d]
                .map(|[x, y]| {
                    document::entities::LwVertex::new(document::types::Vector2::new(x, y))
                })
                .to_vec();
            frame.elevation = elevation;
            frame.normal = text.normal;
            pieces.push(EntityType::LwPolyline(frame));
        }
        pieces.push(EntityType::MText(Box::new(text)));
    } else {
        // The render helper resolves the block's extents anchor, scale,
        // rotation and attribute values.
        if let Some(mut insert) = block_content_insert(doc, ml) {
            insert.common = common_for(ml.block_content_color);
            pieces.push(EntityType::Insert(Box::new(insert)));
        }
    }
    pieces
}

/// The pieces of a leader drawn in `plane`.
fn explode_leader_wire(
    model: &crate::display::wire_model::WireModel,
    common: EntityCommon,
    plane: crate::entities::transform::WorkingPlane,
) -> Vec<EntityType> {
    let restore = |high: &[[f32; 3]], low: crate::display::point_residuals::ResidualView<'_>| -> Vec<Vector3> {
        high.iter()
            .enumerate()
            .map(|(i, h)| {
                let l = low.get(i).unwrap_or([0.0; 3]);
                Vector3::new(
                    h[0] as f64 + l[0] as f64,
                    h[1] as f64 + l[1] as f64,
                    h[2] as f64 + l[2] as f64,
                )
            })
            .collect()
    };
    let points = restore(&model.points, model.points_low.view());
    let fill = restore(&model.fill_tris, crate::display::point_residuals::ResidualView::Xyz(&model.fill_tris_low));
    let mut pieces = Vec::new();
    for (index, run) in points.split(|p| p.x.is_nan()).enumerate() {
        for pair in run.windows(2) {
            // Filled arrows also emit wire outlines; the SOLID owns those edges.
            if index != 0
                && fill.chunks_exact(3).any(|tri| {
                    (0..3).any(|i| {
                        let (a, b) = (tri[i], tri[(i + 1) % 3]);
                        (pair[0] == a && pair[1] == b) || (pair[0] == b && pair[1] == a)
                    })
                })
            {
                continue;
            }
            pieces.push(dim_seg(pair[0], pair[1], &common));
        }
    }
    // A solid stores its corners in its object coordinates.
    let corner = |at: Vector3| {
        let at = plane.to_local(DVec3::new(at.x, at.y, at.z));
        Vector3::new(at.x, at.y, at.z)
    };
    for tri in fill.chunks_exact(3) {
        let corners = [tri[0], tri[1], tri[2]].map(corner);
        let mut solid = document::entities::Solid::triangle(corners[0], corners[1], corners[2]);
        solid.normal = Vector3::new(plane.z.x, plane.z.y, plane.z.z);
        solid.common = common.clone();
        pieces.push(EntityType::Solid(Box::new(solid)));
    }
    pieces
}

fn explode_polyline(p: &Polyline) -> Vec<EntityType> {
    let n = p.vertices.len();
    if n < 2 {
        return vec![];
    }
    let closed = p.flags.is_closed();
    let n_segs = if closed { n } else { n - 1 };
    let mut result = Vec::with_capacity(n_segs);
    for i in 0..n_segs {
        let v0 = &p.vertices[i];
        let v1 = &p.vertices[(i + 1) % n];
        let mut common = p.common.clone();
        common.handle = Handle::NULL;
        result.push(EntityType::Line(LineEnt {
            common,
            start: v0.location,
            end: v1.location,
            ..LineEnt::new()
        }));
    }
    result
}

fn explode_polyline3d(p: &document::entities::Polyline3D) -> Vec<EntityType> {
    let vertices = crate::entities::polyline::drawn_vertices3d(p);
    let n = vertices.len();
    if n < 2 {
        return vec![];
    }
    let closed = p.is_closed();
    let n_segs = if closed { n } else { n - 1 };
    let mut result = Vec::with_capacity(n_segs);
    for i in 0..n_segs {
        let v0 = vertices[i];
        let v1 = vertices[(i + 1) % n];
        let mut common = p.common.clone();
        common.handle = Handle::NULL;
        result.push(EntityType::Line(LineEnt {
            common,
            start: v0.position,
            end: v1.position,
            ..LineEnt::new()
        }));
    }
    result
}

fn explode_polyline2d(p: &Polyline2D) -> Vec<EntityType> {
    // The frame a spline-fit polyline keeps is not part of what it draws.
    let drawn = crate::entities::polyline::drawn_vertices2d(p);
    let vertices = drawn.as_deref().unwrap_or(&p.vertices);
    let n = vertices.len();
    if n < 2 {
        return vec![];
    }
    let closed = p.is_closed();
    let n_segs = if closed { n } else { n - 1 };
    let elevation = p.elevation;
    let normal = DVec3::new(p.normal.x, p.normal.y, p.normal.z)
        .try_normalize()
        .unwrap_or(DVec3::Z);
    let normal = Vector3::new(normal.x, normal.y, normal.z);
    let plane = crate::entities::curve::ocs_plane(normal, elevation);

    let mut result = Vec::with_capacity(n_segs);
    for i in 0..n_segs {
        let v0 = &vertices[i];
        let v1 = &vertices[(i + 1) % n];
        let p0 = [v0.location.x, v0.location.y];
        let p1 = [v1.location.x, v1.location.y];

        if v0.bulge.abs() < 1e-10 {
            let mut common = p.common.clone();
            common.handle = Handle::NULL;
            let start = plane.point_at(p0);
            let end = plane.point_at(p1);
            result.push(EntityType::Line(LineEnt {
                common,
                start: Vector3::new(start[0], start[1], start[2]),
                end: Vector3::new(end[0], end[1], end[2]),
                thickness: p.thickness,
                normal,
                ..LineEnt::new()
            }));
        } else if let Some(arc) =
            bulge_to_arc(p0, p1, v0.bulge, elevation, &p.common, p.thickness, normal)
        {
            result.push(arc);
        }
    }
    result
}

/// The members of `insert`'s block, with every reference that `insert` would skew
/// replaced by the objects it shows. A block reference holds a scale along each of
/// its own axes and nothing else, so one that stands at an angle in an unevenly
/// scaled block has no place of its own: its objects have. Its attribute values
/// become text. A reference that does not explode stays. So does a multiline that
/// `insert` stretches: it holds one scale for the offsets of all its lines.
fn open_skewed_references(
    insert: &document::entities::Insert,
    members: Vec<EntityType>,
    document: &Document,
    annotation_scale_handle: Option<Handle>,
) -> Vec<EntityType> {
    fn open(
        placement: &document::types::Transform,
        members: Vec<EntityType>,
        path: &mut Vec<String>,
        document: &Document,
        annotation_scale_handle: Option<Handle>,
    ) -> Vec<EntityType> {
        let mut out = Vec::with_capacity(members.len());
        for member in members {
            let nested = match &member {
                EntityType::Insert(nested) if skews(placement, nested) => nested,
                EntityType::MLine(line) if stretches(placement, line.normal) => {
                    let lines = explode_entity_in_context(&member, document, annotation_scale_handle);
                    match lines.is_empty() {
                        true => out.push(member),
                        false => out.extend(lines),
                    }
                    continue;
                }
                _ => {
                    out.push(member);
                    continue;
                }
            };
            let name = nested.block_name.to_ascii_uppercase();
            if path.contains(&name) {
                out.push(member);
                continue;
            }
            let pieces = explode_entity_in_context(&member, document, annotation_scale_handle);
            if pieces.is_empty() {
                out.push(member);
                continue;
            }
            let pieces = burst_block_attributes(nested, pieces);
            path.push(name);
            out.extend(open(placement, pieces, path, document, annotation_scale_handle));
            path.pop();
        }
        out
    }
    let mut path = vec![insert.block_name.to_ascii_uppercase()];
    open(&insert.get_transform(), members, &mut path, document, annotation_scale_handle)
}

/// Whether the axes of `nested` are no longer square to one another once `placement`
/// has moved them.
fn skews(placement: &document::types::Transform, nested: &document::entities::Insert) -> bool {
    use document::types::Matrix3;
    let frame = Matrix3::arbitrary_axis(nested.normal) * Matrix3::rotation_z(nested.rotation);
    let [x, y, z] = [Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z]
        .map(|axis| placement.apply_rotation(frame * axis));
    [(x, y), (y, z), (z, x)]
        .iter()
        .any(|(a, b)| a.dot(b).abs() > 1e-6 * a.length() * b.length())
}

/// Whether `placement` takes the plane square to `normal` to another shape: its
/// two axes to different lengths, or out of square.
fn stretches(placement: &document::types::Transform, normal: Vector3) -> bool {
    let frame = document::types::Matrix3::arbitrary_axis(normal);
    let [x, y] = [Vector3::UNIT_X, Vector3::UNIT_Y]
        .map(|axis| placement.apply_rotation(frame * axis));
    let size = x.length().max(y.length());
    (x.length() - y.length()).abs() > 1e-6 * size || x.dot(&y).abs() > 1e-6 * size * size
}

/// Of each label among the `members` of a block, whether its landing says where it
/// stands there.
fn labels_by_their_landing(members: &[EntityType], document: &Document) -> Vec<bool> {
    let stored = members.iter().map(|member| document.get_entity(member.common().handle));
    stored
        .filter_map(|stored| match stored {
            Some(EntityType::MultiLeader(label)) => {
                Some(crate::entities::multileader_text::stands_by_its_landing(label, document))
            }
            _ => None,
        })
        .collect()
}

/// The labels among `pieces`, copies in order of those of a block that a mirrored
/// reference placed, go by the size of their text where they did in the block.
fn settle_mirrored_labels(by_landing: &[bool], pieces: &mut [EntityType], document: &Document) {
    let labels = pieces.iter_mut().filter_map(|piece| match piece {
        EntityType::MultiLeader(label) => Some(label),
        _ => None,
    });
    for (label, by_landing) in labels.zip(by_landing.iter().cycle()) {
        if *by_landing {
            crate::entities::multileader_text::settle(label, document);
        }
    }
}

pub fn normalize_insert_entity(mut entity: EntityType) -> EntityType {
    if let EntityType::Ellipse(ell) = &mut entity {
        let major_len = ell.major_axis_length();
        let full_span = {
            let mut span = ell.end_parameter - ell.start_parameter;
            if span < 0.0 {
                span += std::f64::consts::TAU;
            }
            (span - std::f64::consts::TAU).abs() < 1e-6
        };
        if (ell.minor_axis_ratio - 1.0).abs() < 1e-6 && full_span {
            let mut circle = CircleEnt::new();
            circle.common = ell.common.clone();
            circle.center = ell.center;
            circle.radius = major_len;
            circle.normal = ell.normal;
            entity = EntityType::Circle(circle);
        }
    }

    entity.common_mut().handle = Handle::NULL;
    entity.common_mut().owner_handle = Handle::NULL;
    entity
}

pub fn normalize_entity_for_block(entity: EntityType) -> EntityType {
    entity
}

fn explode_lwpolyline(p: &LwPolyline) -> Vec<EntityType> {
    let Some(p) = lwpolyline_world_xy(p) else {
        return vec![];
    };
    let n = p.vertices.len();
    if n < 2 {
        return vec![];
    }

    let elevation = p.elevation;
    let n_segs = if p.is_closed { n } else { n - 1 };

    let mut result = Vec::with_capacity(n_segs);
    for i in 0..n_segs {
        let v0 = &p.vertices[i];
        let v1 = &p.vertices[(i + 1) % n];

        let p0 = [v0.location.x, v0.location.y];
        let p1 = [v1.location.x, v1.location.y];

        if v0.bulge.abs() < 1e-10 {
            // Straight segment → Line
            let mut common = p.common.clone();
            common.handle = Handle::NULL;
            let line = LineEnt {
                common,
                start: Vector3::new(p0[0], p0[1], elevation),
                end: Vector3::new(p1[0], p1[1], elevation),
                thickness: p.thickness,
                normal: p.normal,
                ..LineEnt::new()
            };
            result.push(EntityType::Line(line));
        } else {
            // Arc segment from bulge
            if let Some(arc) = bulge_to_arc(
                p0,
                p1,
                v0.bulge,
                elevation,
                &p.common,
                p.thickness,
                p.normal,
            ) {
                result.push(arc);
            }
        }
    }
    result
}

/// Convert a polyline bulge segment to an Arc entity.
///   Arc angles are measured from the +X axis.
fn bulge_to_arc(
    p0: [f64; 2],
    p1: [f64; 2],
    bulge: f64,
    elevation: f64,
    common_src: &EntityCommon,
    thickness: f64,
    normal: Vector3,
) -> Option<EntityType> {
    let ba = crate::entities::common::BulgeArc::from_bulge(p0, p1, bulge)?;

    // document Arc is always CCW from start_angle to end_angle. Negative
    // bulge means the polyline goes p0→p1 the CW way around the centre,
    // which is the same circular arc traversed p1→p0 the CCW way — so
    // swap endpoints when bulge < 0.
    let (start_angle, end_angle) = if bulge > 0.0 {
        (norm_angle(ba.start_angle), norm_angle(ba.end_angle))
    } else {
        (norm_angle(ba.end_angle), norm_angle(ba.start_angle))
    };

    let mut common = common_src.clone();
    common.handle = Handle::NULL;

    let arc = ArcEnt {
        common,
        center: Vector3::new(ba.center[0], ba.center[1], elevation),
        radius: ba.radius,
        start_angle,
        end_angle,
        thickness,
        normal,
        ..ArcEnt::new()
    };
    Some(EntityType::Arc(arc))
}

/// Explode a multiline into the Lines it draws. The pieces come from the same
/// `mline_lines` the renderer uses, so they keep the style's elements and
/// offsets, the justification, MLEDIT breaks, joints and end caps (#2538).
fn explode_mline(ml: &MLine, doc: &Document) -> Vec<EntityType> {
    let mut result = Vec::new();
    for element in crate::entities::mline::mline_lines(ml, doc) {
        // Each line takes its element's colour and linetype as they are,
        // ByLayer and ByBlock included: the multiline's own are not part of it.
        let common =
            crate::entities::mline::element_common(ml, element.color, &element.linetype, doc);
        // A NaN point separates the drawn runs of one element (MLEDIT cuts).
        for pair in element.points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if a.iter().chain(&b).any(|v| v.is_nan()) {
                continue;
            }
            let (start, end) = (
                Vector3::new(a[0], a[1], a[2]),
                Vector3::new(b[0], b[1], b[2]),
            );
            if start.distance(&end) <= 1e-12 {
                continue;
            }
            result.push(EntityType::Line(LineEnt {
                common: common.clone(),
                start,
                end,
                ..LineEnt::new()
            }));
        }
    }
    result
}

// ── Region explode ─────────────────────────────────────────────────────────

fn region_piece_common(region: &document::entities::Region) -> EntityCommon {
    let mut common = region.common.clone();
    common.handle = Handle::NULL;
    common.owner_handle = Handle::NULL;
    common.xdictionary_handle = None;
    common.reactors.clear();
    common
}

fn explode_region(region: &document::entities::Region) -> Vec<EntityType> {
    let common = region_piece_common(region);
    let mut out = Vec::new();

    if region.acis_data.has_data() {
        let sat = region.parse_sat().or_else(|| {
            (region.acis_data.is_binary && !region.acis_data.sab_data.is_empty())
                .then(|| document::entities::acis::SabReader::read(&region.acis_data.sab_data).ok())
                .flatten()
        });
        if let Some(sat) = sat {
            let (bodies, _loss) = ocs_solid::lift(&sat);
            for body in &bodies {
                for face in 0..body.brep.faces.len() as u32 {
                    if let Some(profile) = ocs_solid::model::planar_face_profile(&body.brep, face) {
                        append_region_loops(&profile.plane, &profile.loops, &common, &mut out);
                    }
                }
            }
        }
        if out.is_empty() {
            if let Some((plane, loops, _)) = crate::entities::profile::profile_geometry(
                &EntityType::Region(Box::new(region.clone())),
            ) {
                append_region_loops(&plane, &loops, &common, &mut out);
            }
        }
        return out;
    }

    // Fallback for synthetic/legacy wire-only regions without ACIS payload.
    for wire in &region.wires {
        for pair in wire.points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if (b - a).length() <= 1e-12 {
                continue;
            }
            out.push(EntityType::Line(LineEnt {
                common: common.clone(),
                start: a,
                end: b,
                ..LineEnt::new()
            }));
        }
    }
    out
}

#[derive(Debug, Clone)]
struct CircularPiece {
    centre: [f64; 2],
    radius: f64,
    start_pt: [f64; 2],
    mid_pt: [f64; 2],
    end_pt: [f64; 2],
    sweep: f64,
}

fn as_circular_piece(curve: &ocs_geom::geom2d::Curve) -> Option<CircularPiece> {
    use ocs_geom::geom2d::Curve;
    match curve {
        Curve::Circle(circle) if circle.radius > 1e-12 => {
            let centre = circle.centre;
            let radius = circle.radius;
            let start_pt = [centre[0] + radius, centre[1]];
            let mid_pt = [centre[0] - radius, centre[1]];
            let end_pt = start_pt;
            Some(CircularPiece {
                centre,
                radius,
                start_pt,
                mid_pt,
                end_pt,
                sweep: std::f64::consts::TAU,
            })
        }
        Curve::Arc(arc) if arc.radius > 1e-12 => {
            let centre = arc.centre;
            let radius = arc.radius;
            let pt_at = |ang: f64| {
                [
                    centre[0] + radius * ang.cos(),
                    centre[1] + radius * ang.sin(),
                ]
            };
            let start_pt = pt_at(arc.start_angle);
            let end_pt = pt_at(arc.end_angle);
            let diff = (arc.end_angle - arc.start_angle).abs();
            let sweep = if diff <= 1e-12 || (diff - std::f64::consts::TAU).abs() <= 1e-6 {
                std::f64::consts::TAU
            } else {
                diff
            };
            let mid_pt = if (sweep - std::f64::consts::TAU).abs() <= 1e-6 {
                pt_at(arc.start_angle + std::f64::consts::PI)
            } else {
                pt_at((arc.start_angle + arc.end_angle) * 0.5)
            };
            Some(CircularPiece {
                centre,
                radius,
                start_pt,
                mid_pt,
                end_pt,
                sweep,
            })
        }
        Curve::Ellipse(arc) => {
            let maj = arc.ellipse.major_radius;
            let min = arc.ellipse.minor_radius;
            if maj > 1e-12 && (min - maj).abs() <= 1e-6 * (1.0 + maj) {
                let centre = arc.ellipse.centre;
                let radius = (maj + min) * 0.5;
                let start_pt = arc.ellipse.point_at(arc.start_parameter);
                let end_pt = arc.ellipse.point_at(arc.end_parameter);
                let diff = (arc.end_parameter - arc.start_parameter).abs();
                let sweep = if (arc.sweep() - std::f64::consts::TAU).abs() <= 1e-6
                    || diff <= 1e-12
                    || (diff - std::f64::consts::TAU).abs() <= 1e-6
                {
                    std::f64::consts::TAU
                } else {
                    diff
                };
                let mid_pt = if (sweep - std::f64::consts::TAU).abs() <= 1e-6 {
                    arc.ellipse
                        .point_at(arc.start_parameter + std::f64::consts::PI)
                } else {
                    arc.ellipse
                        .point_at((arc.start_parameter + arc.end_parameter) * 0.5)
                };
                Some(CircularPiece {
                    centre,
                    radius,
                    start_pt,
                    mid_pt,
                    end_pt,
                    sweep,
                })
            } else {
                None
            }
        }
        Curve::Nurbs(nurbs) => {
            let p0 = nurbs.point_at(0.0);
            let p1 = nurbs.point_at(0.5);
            let p2 = nurbs.point_at(1.0);
            let d =
                2.0 * (p0[0] * (p1[1] - p2[1]) + p1[0] * (p2[1] - p0[1]) + p2[0] * (p0[1] - p1[1]));
            if d.abs() > 1e-12 {
                let p0_sq = p0[0] * p0[0] + p0[1] * p0[1];
                let p1_sq = p1[0] * p1[0] + p1[1] * p1[1];
                let p2_sq = p2[0] * p2[0] + p2[1] * p2[1];
                let cx =
                    (p0_sq * (p1[1] - p2[1]) + p1_sq * (p2[1] - p0[1]) + p2_sq * (p0[1] - p1[1]))
                        / d;
                let cy =
                    (p0_sq * (p2[0] - p1[0]) + p1_sq * (p0[0] - p2[0]) + p2_sq * (p1[0] - p0[0]))
                        / d;
                let r = (p0[0] - cx).hypot(p0[1] - cy);
                if r > 1e-12 {
                    let tol = 1e-5 * (1.0 + r);
                    let mut is_circle = true;
                    for step in 1..16 {
                        let t = step as f64 / 16.0;
                        let pt = nurbs.point_at(t);
                        if ((pt[0] - cx).hypot(pt[1] - cy) - r).abs() > tol {
                            is_circle = false;
                            break;
                        }
                    }
                    if is_circle {
                        let th0 = (p0[1] - cy).atan2(p0[0] - cx);
                        let th1 = (p1[1] - cy).atan2(p1[0] - cx);
                        let th2 = (p2[1] - cy).atan2(p2[0] - cx);
                        let ccw_span = |from: f64, to: f64| {
                            let mut s = to - from;
                            while s < 0.0 {
                                s += std::f64::consts::TAU;
                            }
                            while s >= std::f64::consts::TAU {
                                s -= std::f64::consts::TAU;
                            }
                            s
                        };
                        let sweep = if ccw_span(th0, th1) <= ccw_span(th0, th2) {
                            ccw_span(th0, th2)
                        } else {
                            ccw_span(th2, th0)
                        };
                        let sweep = if sweep <= 1e-12 {
                            std::f64::consts::TAU
                        } else {
                            sweep
                        };
                        return Some(CircularPiece {
                            centre: [cx, cy],
                            radius: r,
                            start_pt: p0,
                            mid_pt: p1,
                            end_pt: p2,
                            sweep,
                        });
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn append_region_loops(
    plane: &ocs_geom::space::Plane,
    loops: &[Vec<ocs_geom::geom2d::Curve>],
    common: &EntityCommon,
    out: &mut Vec<EntityType>,
) {
    use ocs_geom::geom2d::Curve;
    let Some(normal_arr) = plane.normal() else {
        return;
    };
    let normal = Vector3::new(normal_arr[0], normal_arr[1], normal_arr[2]);
    let normal_tuple = (normal.x, normal.y, normal.z);
    let (ax, ay) = crate::entities::transform::ocs_axes(normal_tuple);
    let ocs_x = DVec3::new(ax.0, ax.1, ax.2);
    let ocs_y = DVec3::new(ay.0, ay.1, ay.2);

    let make_circle = |centre: [f64; 2], radius: f64| -> EntityType {
        let wcs_c = plane.point_at(centre);
        let (ox, oy, oz) = crate::entities::transform::wcs_point_to_ocs(
            (wcs_c[0], wcs_c[1], wcs_c[2]),
            normal_tuple,
        );
        let mut circle = CircleEnt::new();
        circle.common = common.clone();
        circle.center = Vector3::new(ox, oy, oz);
        circle.radius = radius;
        circle.normal = normal;
        EntityType::Circle(circle)
    };

    let make_ellipse = |ellipse: &ocs_geom::geom2d::Ellipse,
                        start_param: f64,
                        end_param: f64|
     -> Option<EntityType> {
        if ellipse.major_radius <= 1e-12 || ellipse.minor_radius <= 1e-12 {
            return None;
        }
        let wcs_c = plane.point_at(ellipse.centre);
        let tip = plane.point_at([
            ellipse.centre[0] + ellipse.major_axis[0] * ellipse.major_radius,
            ellipse.centre[1] + ellipse.major_axis[1] * ellipse.major_radius,
        ]);
        let mut ent = document::entities::Ellipse::new();
        ent.common = common.clone();
        ent.center = Vector3::new(wcs_c[0], wcs_c[1], wcs_c[2]);
        ent.major_axis = Vector3::new(tip[0] - wcs_c[0], tip[1] - wcs_c[1], tip[2] - wcs_c[2]);
        ent.minor_axis_ratio = ellipse.minor_radius / ellipse.major_radius;
        ent.start_parameter = start_param;
        ent.end_parameter = end_param;
        ent.normal = normal;
        Some(EntityType::Ellipse(Box::new(ent)))
    };

    let make_arc_from_piece = |piece: &CircularPiece| -> EntityType {
        let wcs_c = DVec3::from_array(plane.point_at(piece.centre));
        let (ox, oy, oz) = crate::entities::transform::wcs_point_to_ocs(
            (wcs_c.x, wcs_c.y, wcs_c.z),
            normal_tuple,
        );
        let wcs_start = DVec3::from_array(plane.point_at(piece.start_pt));
        let wcs_mid = DVec3::from_array(plane.point_at(piece.mid_pt));
        let wcs_end = DVec3::from_array(plane.point_at(piece.end_pt));

        let start_dir = wcs_start - wcs_c;
        let mid_dir = wcs_mid - wcs_c;
        let end_dir = wcs_end - wcs_c;

        let ang_start = norm_angle(start_dir.dot(ocs_y).atan2(start_dir.dot(ocs_x)));
        let ang_mid = norm_angle(mid_dir.dot(ocs_y).atan2(mid_dir.dot(ocs_x)));
        let ang_end = norm_angle(end_dir.dot(ocs_y).atan2(end_dir.dot(ocs_x)));

        let ccw_span = |from: f64, to: f64| {
            let mut d = to - from;
            while d < 0.0 {
                d += std::f64::consts::TAU;
            }
            while d >= std::f64::consts::TAU {
                d -= std::f64::consts::TAU;
            }
            d
        };

        let total_ccw = ccw_span(ang_start, ang_end);
        let mid_ccw = ccw_span(ang_start, ang_mid);

        let (start_angle, end_angle) = if mid_ccw <= total_ccw {
            (ang_start, ang_end)
        } else {
            (ang_end, ang_start)
        };

        let mut arc = ArcEnt::new();
        arc.common = common.clone();
        arc.center = Vector3::new(ox, oy, oz);
        arc.radius = piece.radius;
        arc.start_angle = start_angle;
        arc.end_angle = end_angle;
        arc.normal = normal;
        EntityType::Arc(arc)
    };

    for ring in loops {
        // Collapse a closed loop of circular arcs/curves into one Circle.
        let circular_pieces: Vec<CircularPiece> =
            ring.iter().filter_map(as_circular_piece).collect();
        if circular_pieces.len() == ring.len() && !circular_pieces.is_empty() {
            let first = &circular_pieces[0];
            let tol = 1e-5 * (1.0 + first.radius);
            let same_circle = circular_pieces.iter().all(|p| {
                (p.centre[0] - first.centre[0]).hypot(p.centre[1] - first.centre[1]) <= tol
                    && (p.radius - first.radius).abs() <= tol
            });
            let total_sweep: f64 = circular_pieces.iter().map(|p| p.sweep).sum();
            if same_circle && (total_sweep - std::f64::consts::TAU).abs() <= 1e-4 {
                out.push(make_circle(first.centre, first.radius));
                continue;
            }
        }

        // Collapse a closed loop of coaxial equal-axes elliptical arcs into one full Ellipse.
        if let [Curve::Ellipse(first), rest @ ..] = ring.as_slice() {
            let tol = 1e-6 * (1.0 + first.ellipse.major_radius);
            let same_ellipse = rest.iter().all(|piece| {
                matches!(
                    piece,
                    Curve::Ellipse(arc)
                        if (arc.ellipse.centre[0] - first.ellipse.centre[0])
                            .hypot(arc.ellipse.centre[1] - first.ellipse.centre[1])
                            <= tol
                            && (arc.ellipse.major_radius - first.ellipse.major_radius).abs() <= tol
                            && (arc.ellipse.minor_radius - first.ellipse.minor_radius).abs() <= tol
                            && (arc.ellipse.major_axis[0] * first.ellipse.major_axis[0]
                                + arc.ellipse.major_axis[1] * first.ellipse.major_axis[1]
                                - 1.0)
                                .abs()
                                <= 1e-6
                )
            });
            let total_sweep: f64 = ring
                .iter()
                .map(|piece| match piece {
                    Curve::Ellipse(arc) => {
                        let diff = (arc.end_parameter - arc.start_parameter).abs();
                        if (arc.sweep() - std::f64::consts::TAU).abs() <= 1e-6
                            || diff <= 1e-12
                            || (diff - std::f64::consts::TAU).abs() <= 1e-6
                        {
                            std::f64::consts::TAU
                        } else {
                            diff
                        }
                    }
                    _ => 0.0,
                })
                .sum();
            if same_ellipse && (total_sweep - std::f64::consts::TAU).abs() <= 1e-5 {
                if let Some(ent) = make_ellipse(&first.ellipse, 0.0, std::f64::consts::TAU) {
                    out.push(ent);
                    continue;
                }
            }
        }

        for piece in ring {
            if let Some(circ) = as_circular_piece(piece) {
                if (circ.sweep - std::f64::consts::TAU).abs() <= 1e-6 {
                    out.push(make_circle(circ.centre, circ.radius));
                } else {
                    out.push(make_arc_from_piece(&circ));
                }
                continue;
            }
            match piece {
                Curve::Line(line) => {
                    let start = plane.point_at(line.start);
                    let end = plane.point_at(line.end);
                    let s = Vector3::new(start[0], start[1], start[2]);
                    let e = Vector3::new(end[0], end[1], end[2]);
                    if (e - s).length() <= 1e-12 {
                        continue;
                    }
                    out.push(EntityType::Line(LineEnt {
                        common: common.clone(),
                        start: s,
                        end: e,
                        normal,
                        ..LineEnt::new()
                    }));
                }
                Curve::Ellipse(arc) => {
                    let (start_param, end_param) =
                        if (arc.sweep() - std::f64::consts::TAU).abs() <= 1e-6 {
                            (0.0, std::f64::consts::TAU)
                        } else if arc.end_parameter > arc.start_parameter {
                            (arc.start_parameter, arc.end_parameter)
                        } else {
                            (
                                arc.start_parameter,
                                arc.end_parameter + std::f64::consts::TAU,
                            )
                        };
                    if let Some(ent) = make_ellipse(&arc.ellipse, start_param, end_param) {
                        out.push(ent);
                    }
                }
                Curve::Nurbs(nurbs) => {
                    let mut spline = document::entities::Spline::new();
                    spline.common = common.clone();
                    spline.degree = nurbs.degree() as i32;
                    spline.knots = nurbs.knots().to_vec();
                    spline.control_points = nurbs
                        .control_points()
                        .iter()
                        .map(|&uv| {
                            let p = plane.point_at(uv);
                            Vector3::new(p[0], p[1], p[2])
                        })
                        .collect();
                    if nurbs.is_rational() {
                        spline.weights = nurbs.weights().to_vec();
                        spline.flags.rational = true;
                    }
                    spline.flags.planar = true;
                    spline.flags.closed = nurbs.is_closed();
                    spline.normal = normal;
                    out.push(EntityType::Spline(Box::new(spline)));
                }
                _ => {}
            }
        }
    }
}

// ── Dimension explode ──────────────────────────────────────────────────────

/// Convert a Dimension entity into Lines (geometry) + Text (label).
/// A NULL-handle line segment for a baked dimension block.
fn dim_seg(a: Vector3, b: Vector3, common: &document::entities::EntityCommon) -> EntityType {
    let mut c = common.clone();
    c.handle = Handle::NULL;
    EntityType::Line(LineEnt {
        common: c,
        start: a,
        end: b,
        ..LineEnt::new()
    })
}

/// The circle an angular or arc length dimension's line runs along.
fn angular_circle(dim: &Dimension) -> Option<(Vector3, f64)> {
    let (centre, on_arc) = match dim {
        Dimension::Angular3Pt(d) => (d.angle_vertex, d.definition_point),
        Dimension::Arc(d) => (d.center_point, d.definition_point),
        Dimension::Angular2Ln(d) => {
            let (u, v) = (d.second_point - d.first_point, d.definition_point - d.angle_vertex);
            let turn = u.x * v.y - u.y * v.x;
            let off = d.angle_vertex - d.first_point;
            let t = (off.x * v.y - off.y * v.x) / turn;
            let vertex = d.first_point + u * t;
            (vertex.x.is_finite() && vertex.y.is_finite()).then_some((vertex, d.dimension_arc))?
        }
        _ => return None,
    };
    let radius = (on_arc.x - centre.x).hypot(on_arc.y - centre.y);
    (radius > 1e-9).then_some((centre, radius))
}

/// Takes the chords of the circle out of `pieces` and gives the arcs they
/// stand for, as start angle and sweep; chords that meet are one arc. The
/// layout builds a curved dimension line from chords, some of them cut at
/// the text, so a piece's end can lie as far inside as a chord does.
fn arcs_from_chords(
    pieces: &mut Vec<(Vector3, Vector3)>,
    centre: Vector3,
    radius: f64,
) -> Vec<(f64, f64)> {
    let on = |p: &Vector3| ((p.x - centre.x).hypot(p.y - centre.y) - radius).abs() <= radius * 6e-4;
    let angle = |p: &Vector3| (p.y - centre.y).atan2(p.x - centre.x);
    let mut arcs: Vec<(f64, f64)> = Vec::new();
    pieces.retain(|(a, b)| {
        if !on(a) || !on(b) || a.distance(b) >= radius {
            return true;
        }
        let from = angle(a);
        let sweep = short_turn(angle(b) - from);
        match arcs.last_mut() {
            Some((start, turned))
                if *turned * sweep > 0.0 && short_turn(*start + *turned - from).abs() < 1e-4 =>
            {
                *turned += sweep;
            }
            _ if sweep.abs() > 1e-9 => arcs.push((from, sweep)),
            _ => {}
        }
        false
    });
    arcs
}

/// `angle` as the short way round.
fn short_turn(angle: f64) -> f64 {
    let turned = angle.rem_euclid(std::f64::consts::TAU);
    if turned > std::f64::consts::PI { turned - std::f64::consts::TAU } else { turned }
}

fn dim_geom_entities(
    geometry: &crate::display::dim_geom::DimGeom,
    first_ext_common: &document::entities::EntityCommon,
    second_ext_common: &document::entities::EntityCommon,
    dim_common: &document::entities::EntityCommon,
    join_dim_line: bool,
    circle: Option<(Vector3, f64)>,
) -> Vec<EntityType> {
    let mut entities = Vec::new();
    let origin = geometry.origin;
    let point = |value: [f32; 3]| {
        Vector3::new(
            value[0] as f64 + origin.x,
            value[1] as f64 + origin.y,
            value[2] as f64 + origin.z,
        )
    };
    // A dimension linetype applies to its line and leader. Open arrowheads
    // and ticks use continuous strokes, as in the live picture.
    let mut arrow_common = dim_common.clone();
    arrow_common.linetype = "Continuous".into();
    arrow_common.linetype_handle = None;
    let (first, second) = geometry
        .ext_lines
        .split_at(geometry.ext2_start.unwrap_or(geometry.ext_lines.len()));
    let segments = |points: &[[f32; 3]]| -> Vec<([f32; 3], [f32; 3])> {
        points
            .split(|point| point[0].is_nan())
            .flat_map(|run| run.windows(2).map(|pair| (pair[0], pair[1])))
            .collect()
    };
    // A filled arrowhead is its SOLID; its outline would draw it twice.
    let fill_edge = |fill: &[[f32; 3]], a: [f32; 3], b: [f32; 3]| {
        fill.chunks_exact(3).any(|triangle| {
            let corner = |p: [f32; 3]| triangle.iter().any(|q| same_point(*q, p));
            corner(a) && corner(b)
        })
    };
    let mut dim_lines = segments(&geometry.dim_lines);
    if let Some((centre, radius)) = circle {
        let mut run = geometry.dim_lines.clone();
        crate::display::dim_geom::trim_lines_at_arrow_bases(&mut run, &geometry.arrow_bases);
        let mut pieces: Vec<_> = segments(&run).iter().map(|(a, b)| (point(*a), point(*b))).collect();
        for (start, sweep) in arcs_from_chords(&mut pieces, centre, radius) {
            let (from, to) = if sweep < 0.0 { (start + sweep, start) } else { (start, start + sweep) };
            let mut arc = ArcEnt::new();
            arc.common = dim_common.clone();
            arc.common.handle = Handle::NULL;
            arc.center = centre;
            arc.radius = radius;
            arc.start_angle = norm_angle(from);
            arc.end_angle = norm_angle(to);
            entities.push(EntityType::Arc(arc));
        }
        entities.extend(pieces.into_iter().map(|(a, b)| dim_seg(a, b, dim_common)));
        dim_lines.clear();
    }
    let mut arrow_lines = segments(&geometry.arrow_lines);
    arrow_lines.retain(|(a, b)| !fill_edge(&geometry.arrow_fill, *a, *b));
    for (pieces, common) in [
        (segments(first), first_ext_common),
        (segments(second), second_ext_common),
        (
            if join_dim_line { join_collinear(dim_lines) } else { dim_lines },
            dim_common,
        ),
        (arrow_lines, &arrow_common),
    ] {
        for (a, b) in pieces {
            entities.push(dim_seg(point(a), point(b), common));
        }
    }
    let solids = |fill: &[[f32; 3]], common: &EntityCommon| -> Vec<EntityType> {
        fill.chunks_exact(3)
            .map(|triangle| {
                let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(point);
                let mut solid = document::entities::Solid::triangle(a, b, c);
                solid.common = common.clone();
                solid.common.handle = Handle::NULL;
                EntityType::Solid(Box::new(solid))
            })
            .collect()
    };
    entities.extend(solids(&geometry.arrow_fill, dim_common));
    // The members of a custom arrow block keep a colour of their own.
    for part in &geometry.arrow_parts {
        let common = in_own_colour(&arrow_common, part.color);
        for (a, b) in segments(&part.lines) {
            if !fill_edge(&part.fill, a, b) {
                entities.push(dim_seg(point(a), point(b), &common));
            }
        }
        entities.extend(solids(&part.fill, &common));
    }
    entities
}

fn same_point(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= 1e-5 * (1.0 + a[i].abs().max(b[i].abs())))
}

/// Joins segments that meet end to end on one straight line, so a dimension
/// line the layout built in pieces is written as one line where nothing
/// breaks it.
fn join_collinear(mut pieces: Vec<([f32; 3], [f32; 3])>) -> Vec<([f32; 3], [f32; 3])> {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    // Two pieces sharing end `shared` that run from it in opposite directions
    // along one line join into the piece between their far ends.
    let join = |shared: [f32; 3], far_a: [f32; 3], far_b: [f32; 3]| {
        let (u, v) = (sub(far_a, shared), sub(far_b, shared));
        let dot = u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let scale = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt()
            * (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let along = scale > 0.0 && cross.iter().all(|c| c.abs() <= 1e-5 * scale);
        (dot < 0.0 && along).then_some((far_a, far_b))
    };
    'search: loop {
        for i in 0..pieces.len() {
            for j in i + 1..pieces.len() {
                let ((a0, a1), (b0, b1)) = (pieces[i], pieces[j]);
                let joined = [(a1, a0, b0, b1), (a1, a0, b1, b0), (a0, a1, b0, b1), (a0, a1, b1, b0)]
                    .into_iter()
                    .find_map(|(end, far_a, start, far_b)| {
                        same_point(end, start).then(|| join(end, far_a, far_b)).flatten()
                    });
                if let Some(piece) = joined {
                    pieces[i] = piece;
                    pieces.remove(j);
                    continue 'search;
                }
            }
        }
        return pieces;
    }
}

/// Resolved, DIMSCALE-applied dimension metrics for baking.
struct DimMetrics {
    dimclrd: i16,
    dimclre: i16,
    dimclrt: i16,
    dimlwd: i16,
    dimlwe: i16,
    dimltype: Handle,
    dimltex1: Handle,
    dimltex2: Handle,
    arrow1: crate::display::dim_geom::ArrowKind,
    arrow2: crate::display::dim_geom::ArrowKind,
}

fn dim_metrics(dim: &Dimension, doc: &Document) -> DimMetrics {
    let effective_style = crate::entities::dimension::dimension_source_style(doc, dim)
        .map(|style| crate::entities::dimension::resolved_dimension_style(style, dim, doc));
    let style = effective_style.as_ref();
    let scale = style
        .map(|s| {
            if s.dimscale > 1e-6 {
                s.dimscale
            } else {
                annotative_picture_scale(dim, doc)
            }
        })
        .unwrap_or(1.0);
    use crate::scene::convert::tessellate::arrow_from_block;
    use crate::display::dim_geom::ArrowKind;
    let dimasz = style
        .map(|s| s.dimasz * scale)
        .unwrap_or(0.18 * scale)
        .max(1e-6);
    let dimtsz = style.map(|s| s.dimtsz * scale).unwrap_or(0.0);
    let asz = dimasz as f32;
    let (arrow1, arrow2) = if dimtsz > 1e-9 {
        let t = ArrowKind::Tick {
            size: dimtsz as f32,
            width: 0.0,
        };
        (t.clone(), t)
    } else if let Some(s) = style {
        if matches!(dim, Dimension::Radius(_) | Dimension::LargeRadial(_)) {
            let arrow = arrow_from_block(doc, s.dimldrblk, asz);
            (arrow.clone(), arrow)
        } else if matches!(dim, Dimension::Diameter(_)) {
            use crate::entities::dim_override as ov;
            let data = &dim.base().common.extended_data;
            let first = ov::handle(data, ov::DIMBLK1).unwrap_or(if s.dimsah {
                s.dimblk1
            } else {
                s.dimblk
            });
            let second = ov::handle(data, ov::DIMBLK2).unwrap_or(if s.dimsah {
                s.dimblk2
            } else {
                s.dimblk
            });
            (
                arrow_from_block(doc, first, asz),
                arrow_from_block(doc, second, asz),
            )
        } else if s.dimsah {
            (
                arrow_from_block(doc, s.dimblk1, asz),
                arrow_from_block(doc, s.dimblk2, asz),
            )
        } else {
            let a = arrow_from_block(doc, s.dimblk, asz);
            (a.clone(), a)
        }
    } else {
        let a = ArrowKind::Triangle {
            size: asz,
            filled: true,
            size_mul: 1.0,
        };
        (a.clone(), a)
    };
    DimMetrics {
        dimclrd: style.map(|s| s.dimclrd).unwrap_or(0),
        dimclre: style.map(|s| s.dimclre).unwrap_or(0),
        dimclrt: style.map(|s| s.dimclrt).unwrap_or(0),
        dimlwd: style.map(|s| s.dimlwd).unwrap_or(-2),
        dimlwe: style.map(|s| s.dimlwe).unwrap_or(-2),
        dimltype: style.map(|s| s.dimltex_handle).unwrap_or(Handle::NULL),
        dimltex1: style.map(|s| s.dimltex1_handle).unwrap_or(Handle::NULL),
        dimltex2: style.map(|s| s.dimltex2_handle).unwrap_or(Handle::NULL),
        arrow1,
        arrow2,
    }
}

/// A baked sub-entity common with a per-element dimension colour / lineweight.
/// A DIMCLR* of 0 (ByBlock) or 256 (ByLayer) keeps the dimension's own colour
/// so the block inherits it; a specific ACI overrides. DIMLW* < 0 (ByBlock /
/// ByLayer) keeps the dimension's lineweight.
fn dim_common(
    base: &document::entities::EntityCommon,
    clr: i16,
    lw: i16,
) -> document::entities::EntityCommon {
    let mut c = base.clone();
    c.handle = Handle::NULL;
    // A baked child must not claim its dimension's extension dictionary:
    // xdict ownership is exclusive, and a second claimant fails file
    // validation with "Extension dictionary <H> Cannot access".
    c.xdictionary_handle = None;
    if clr != 0 && clr != 256 {
        c.color = document::types::Color::from_index(clr);
        c.color_name = None;
        c.color_book_handle = None;
    }
    if lw >= 0 {
        c.line_weight = document::types::LineWeight::from_value(lw);
    }
    c
}

fn with_dim_linetype(
    mut common: document::entities::EntityCommon,
    doc: &Document,
    handle: Handle,
) -> document::entities::EntityCommon {
    common.linetype = doc
        .line_types
        .iter()
        .find(|line_type| line_type.handle == handle)
        .map(|line_type| line_type.name.clone())
        .unwrap_or_else(|| "Continuous".to_string());
    common.linetype_handle = (!handle.is_null()).then_some(handle);
    common
}

pub fn explode_dimension(dim: &Dimension, doc: &Document) -> Vec<EntityType> {
    if let Some((local, normal)) = crate::entities::dimension::dimension_in_ocs(dim) {
        let (x_axis, y_axis) =
            crate::entities::transform::ocs_axes((normal.x, normal.y, normal.z));
        let plane = WorkingPlane::new(
            DVec3::ZERO,
            DVec3::new(x_axis.0, x_axis.1, x_axis.2),
            DVec3::new(y_axis.0, y_axis.1, y_axis.2),
        );
        return explode_dimension(&local, doc)
            .into_iter()
            .map(|entity| plane.place_entity(entity))
            .collect();
    }

    let base = dim.base();
    let met = dim_metrics(dim, doc);
    // Per-element commons so a baked block keeps the style's colours/lineweights:
    // extension lines (DIMCLRE/DIMLWE), dimension line + arrows + centre mark
    // (DIMCLRD/DIMLWD), text (DIMCLRT).
    let ext_c = dim_common(&base.common, met.dimclre, met.dimlwe);
    let dim_c = dim_common(&base.common, met.dimclrd, met.dimlwd);
    // DIMLTEX1 / DIMLTEX2 / DIMLTYPE go into the baked block; an unset one keeps
    // the dimension's own linetype.
    let mut result: Vec<EntityType> = Vec::new();

    // Helper: make a line segment with a given common.
    let make_seg = |a: &Vector3, b: &Vector3, common: &EntityCommon| -> EntityType {
        let mut c = common.clone();
        c.handle = Handle::NULL;
        EntityType::Line(LineEnt {
            common: c,
            start: *a,
            end: *b,
            ..LineEnt::new()
        })
    };

    let geometry = crate::entities::dimension::baked_dimension_geometry(
        dim,
        doc,
        annotative_picture_scale(dim, doc),
        &met.arrow1,
        &met.arrow2,
        crate::entities::dimension::dimension_source_style(doc, dim).map_or(1.5, |style| {
            crate::scene::creation_style::dim_style_extras(doc, style.handle).jog_height
        }),
    );
    let line_common = |common: &EntityCommon, linetype: Handle| {
        if linetype.is_null() && !matches!(dim, Dimension::Diameter(_) | Dimension::LargeRadial(_))
        {
            common.clone()
        } else {
            with_dim_linetype(common.clone(), doc, linetype)
        }
    };
    result.extend(dim_geom_entities(
        &geometry,
        &line_common(&ext_c, met.dimltex1),
        &line_common(&ext_c, met.dimltex2),
        &line_common(&dim_c, met.dimltype),
        // A diameter keeps the two halves that meet at the centre.
        matches!(dim, Dimension::Linear(_) | Dimension::Aligned(_)),
        angular_circle(dim),
    ));

    let symbol_points = crate::entities::dimension::baked_arc_length_symbol_points(dim, doc, 1.0);
    if symbol_points.len() > 1 {
        let text_c = dim_common(&base.common, met.dimclrt, -2);
        for pair in symbol_points.windows(2) {
            result.push(make_seg(&pair[0], &pair[1], &text_c));
        }
    }

    // Measurement text is the live render's own Text/MText entity (value,
    // position, height, rotation, alignment, text style, MText handling all
    // shared), so the baked block matches the on-screen dimension and the label
    // doesn't shift when the file is saved and reopened. `None` = suppressed.
    for mut tent in crate::entities::dimension::baked_dimension_text_entities(
        dim,
        doc,
        annotative_picture_scale(dim, doc),
    ) {
        // Apply the text colour / lineweight (DIMCLRT) onto the entity.
        let mut tc = dim_common(&base.common, met.dimclrt, -2);
        tent.common_mut().color = tc.color;
        tent.common_mut().color_name = tc.color_name.take();
        tent.common_mut().color_book_handle = tc.color_book_handle;
        tent.common_mut().line_weight = tc.line_weight;
        // The live-render text entity carries the dimension's dictionary;
        // the baked copy must not share it (see above).
        tent.common_mut().xdictionary_handle = None;
        // Nor its handle: EXPLODE erases the dimension, and a new object under
        // an erased handle is a second member of its block, which DXF writes
        // twice.
        tent.common_mut().handle = Handle::NULL;
        tent.common_mut().reactors.clear();
        result.push(tent);
    }

    result
}

// ── Dimension block baking (DWG/DXF interop) ────────────────────────────────

/// Mirror each dimension's authoritative geometric definition point into
/// `base.definition_point`, which is the field the DWG/DXF writer emits as
/// group 10. Edits (grips, properties, transforms) update the per-type struct
/// field but not `base`, so without this the saved group 10 goes stale and the
/// dimension's line / leader / origin jumps on reload (#181). Angular-2-line
/// keeps a distinct base point (the second line's point) and is left alone.
fn sync_dimension_base_points_and_collect_pending(doc: &mut Document) -> Vec<Handle> {
    let existing_blocks: rustc_hash::FxHashSet<String> = doc
        .block_records
        .iter()
        .map(|record| record.name.to_ascii_lowercase())
        .collect();
    let in_definitions: rustc_hash::FxHashSet<Handle> =
        constraint_dimensions_in_definitions(doc).into_iter().collect();
    let dimensions: Vec<(Handle, Option<Vector3>, bool)> = doc
        .entities()
        .filter_map(|entity| {
            let EntityType::Dimension(dimension) = entity else {
                return None;
            };
            let definition_point = match &**dimension {
                Dimension::Linear(value) => Some(value.definition_point),
                Dimension::Aligned(value) => Some(value.definition_point),
                Dimension::Radius(value) => Some(value.definition_point),
                Dimension::Diameter(value) => Some(value.definition_point),
                Dimension::Ordinate(value) => Some(value.definition_point),
                Dimension::Angular3Pt(value) => Some(value.definition_point),
                Dimension::Arc(value) => Some(value.definition_point),
                Dimension::LargeRadial(value) => Some(value.definition_point),
                Dimension::Angular2Ln(_) => None,
            };
            let base = dimension.base();
            if in_definitions.contains(&base.common.handle) {
                return None;
            }
            let needs_sync = definition_point.filter(|point| *point != base.definition_point);
            let block_missing = base.block_name.trim().is_empty()
                || !existing_blocks.contains(&base.block_name.to_ascii_lowercase());
            Some((base.common.handle, needs_sync, block_missing))
        })
        .collect();
    // A `*D` picture is one dimension's own geometry. Files that point several
    // dimensions at one block would save the same picture for all of them, so
    // every sharer is rebaked into a block of its own.
    let shared = shared_dimension_blocks(doc);
    let dimensions: Vec<(Handle, Option<Vector3>, bool)> = dimensions
        .into_iter()
        .map(|(handle, point, missing)| {
            let shares = match doc.get_entity(handle) {
                Some(EntityType::Dimension(d)) => {
                    shared.contains(&d.base().block_name.to_ascii_uppercase())
                }
                _ => false,
            };
            (handle, point, missing || shares)
        })
        .collect();

    let mut pending = Vec::new();
    for (handle, definition_point, block_missing) in dimensions {
        if let Some(point) = definition_point {
            if let Some(EntityType::Dimension(dimension)) = doc.get_entity_mut(handle) {
                dimension.base_mut().definition_point = point;
            }
        }
        if block_missing {
            // An edit may leave group 42 behind; a stale one would make the
            // reopened drawing prefer a picture the edit left behind.
            if let Some(EntityType::Dimension(dimension)) = doc.get_entity_mut(handle) {
                let measured = dimension.stored_measurement();
                if measured.abs() > 1e-9 {
                    dimension.base_mut().actual_measurement = measured;
                }
            }
            pending.push(handle);
        }
    }
    pending
}

/// Upper-cased `*D` block names more than one dimension refers to, counting
/// dimensions inside block definitions too.
fn shared_dimension_blocks(doc: &Document) -> rustc_hash::FxHashSet<String> {
    let mut seen = rustc_hash::FxHashSet::default();
    let mut shared = rustc_hash::FxHashSet::default();
    // The layout records hold the drawing's own entities again; count each
    // dimension once.
    let mut counted = rustc_hash::FxHashSet::default();
    let nested = doc
        .block_records
        .iter()
        .flat_map(|record| record.entity_handles.iter())
        .filter_map(|handle| doc.get_entity(*handle));
    for entity in doc.entities().chain(nested) {
        let EntityType::Dimension(d) = entity else {
            continue;
        };
        if !counted.insert(d.base().common.handle) {
            continue;
        }
        let name = d.base().block_name.to_ascii_uppercase();
        if name.starts_with("*D") && !seen.insert(name.clone()) {
            shared.insert(name);
        }
    }
    shared
}

/// Remove `*D` pictures no dimension, insert or scale representation refers to
/// any more: a rotated
/// or mirrored dimension detaches its old one (kept in the open drawing so an
/// undo can point back to it), which a saved file should not carry.
fn drop_detached_dimension_blocks(doc: &mut Document) {
    let named: std::collections::HashSet<String> = doc
        .entities()
        .chain(
            doc.block_records
                .iter()
                .flat_map(|record| record.entity_handles.iter())
                .filter_map(|handle| doc.get_entity(*handle)),
        )
        .filter_map(|entity| match entity {
            EntityType::Dimension(d) => Some(d.base().block_name.to_ascii_uppercase()),
            EntityType::Insert(insert) => Some(insert.block_name.to_ascii_uppercase()),
            _ => None,
        })
        .collect();
    // An annotative dimension draws each scale representation from a block of
    // its own, which only the representation refers to.
    let represented: std::collections::HashSet<Handle> = doc
        .objects
        .values()
        .filter_map(|object| match object {
            document::objects::ObjectType::ObjectContextData(leaf) => match &leaf.kind {
                document::objects::ObjectContextKind::Dim(context) => Some(context.block),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let detached: Vec<String> = doc
        .block_records
        .iter()
        .filter(|record| {
            let upper = record.name.to_ascii_uppercase();
            upper.starts_with("*D")
                && !named.contains(&upper)
                && !represented.contains(&record.handle)
        })
        .map(|record| record.name.clone())
        .collect();
    for name in detached {
        if let Some(record) = doc.block_records.remove(&name) {
            let mut owned = record.entity_handles.clone();
            owned.push(record.block_entity_handle);
            owned.push(record.block_end_handle);
            for handle in owned {
                if !handle.is_null() {
                    doc.remove_entity(handle);
                }
            }
        }
    }
}

/// Smallest free `*D<n>` anonymous block name in `doc`.
fn next_dimension_block_name(doc: &Document, next: &mut u64) -> String {
    loop {
        let n = *next;
        *next = (*next).saturating_add(1);
        let cand = format!("*D{n}");
        if doc.block_records.get(&cand).is_none() {
            return cand;
        }
    }
}

inventory::submit!(crate::entities::dimension::DimensionBlockBaker(bake_dimension_blocks));

const DEFPOINTS: &str = "Defpoints";

/// The points a dimension is defined by, as other programs keep them in its
/// block: on the layer that does not plot.
fn definition_points(dim: &Dimension) -> Vec<EntityType> {
    let mut common = dim_common(&dim.base().common, 0, -1);
    common.layer = DEFPOINTS.into();
    common.layer_handle = None;
    common.color = document::types::Color::ByBlock;
    common.color_name = None;
    common.color_book_handle = None;
    common.reactors.clear();
    crate::entities::dimension::dimension_snap_pts(dim)
        .into_iter()
        .filter(|(at, _)| at.is_finite())
        .map(|(at, _)| {
            let mut point = document::entities::Point::at(Vector3::new(at.x, at.y, at.z));
            point.common = common.clone();
            EntityType::Point(point)
        })
        .collect()
}

/// The dimensions of dynamic dimensional constraints inside block
/// definitions.
fn constraint_dimensions_in_definitions(doc: &Document) -> Vec<Handle> {
    let spaces: rustc_hash::FxHashSet<Handle> = doc
        .block_records
        .iter()
        .filter(|record| record.is_layout() || record.is_model_space() || record.is_paper_space())
        .map(|record| record.handle)
        .collect();
    doc.entities()
        .filter_map(|entity| match entity {
            EntityType::Dimension(dimension) => Some(&dimension.base().common),
            _ => None,
        })
        .filter(|common| {
            common.layer.eq_ignore_ascii_case(crate::entities::dimension::DYNAMIC_DIMENSION_LAYER)
                && !common.owner_handle.is_null()
                && !spaces.contains(&common.owner_handle)
        })
        .map(|common| common.handle)
        .collect()
}

/// A constraint's dimension inside a block definition has no picture block, as
/// in the reference application's own drawings: it refuses a DXF whose
/// definition names a `*D` block that comes later in the file (#6376).
fn leave_constraint_pictures_out(doc: &mut Document) {
    for handle in constraint_dimensions_in_definitions(doc) {
        if let Some(EntityType::Dimension(dimension)) = doc.get_entity_mut(handle) {
            let base = dimension.base_mut();
            if base.block_name.to_ascii_uppercase().starts_with("*D") {
                base.block_name.clear();
            }
        }
    }
}

/// Build missing anonymous dimension geometry blocks before writing.
pub fn bake_dimension_blocks(doc: &mut Document) {
    leave_constraint_pictures_out(doc);
    drop_detached_dimension_blocks(doc);
    // Keep group-10 in step and find missing blocks in one entity pass. Existing
    // `*D` blocks are the save cache: only invalidated/new dimensions enter the
    // relatively expensive geometry generation below.
    let pending = sync_dimension_base_points_and_collect_pending(doc);
    let dimensions: Vec<(Handle, Dimension)> = pending
        .into_iter()
        .filter_map(|handle| match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => Some((handle, (**d).clone())),
            _ => None,
        })
        .collect();

    use crate::par::prelude::*;
    let doc_ref: &Document = doc;
    let generated: Vec<(Handle, Vec<EntityType>)> = dimensions
        .par_iter()
        .map(|(handle, dim)| {
            let mut parts = explode_dimension(dim, doc_ref);
            if !parts.is_empty() {
                parts.extend(definition_points(dim));
            }
            (*handle, parts)
        })
        .collect();
    if generated.iter().any(|(_, parts)| !parts.is_empty()) && !doc.layers.contains(DEFPOINTS) {
        let mut layer = document::tables::Layer::new(DEFPOINTS);
        layer.handle = doc.allocate_handle();
        layer.is_plottable = false;
        let _ = doc.layers.add(layer);
    }

    let mut next_block_number = 0u64;
    for (handle, subs) in generated {
        if subs.is_empty() {
            continue;
        }

        let name = next_dimension_block_name(doc, &mut next_block_number);
        let next = doc.next_handle();
        let br_handle = Handle::new(next);
        let block_handle = Handle::new(next + 1);

        let mut br = BlockRecord::new(&name);
        br.handle = br_handle;
        br.block_entity_handle = block_handle;
        br.flags.anonymous = true;
        if doc.block_records.add(br).is_err() {
            continue;
        }

        let mut block = Block::new(&name, Vector3::new(0.0, 0.0, 0.0));
        block.common.handle = block_handle;
        block.common.owner_handle = br_handle;
        let _ = doc.add_entity(EntityType::Block(Box::new(block)));

        for mut sub in subs {
            sub.common_mut().handle = Handle::NULL;
            sub.common_mut().owner_handle = br_handle;
            let _ = doc.add_entity(sub);
        }

        // The terminator is allocated after the body so handle order matches
        // record order inside the definition.
        let end_handle = doc.allocate_handle();
        let mut block_end = BlockEnd::new();
        block_end.common.handle = end_handle;
        block_end.common.owner_handle = br_handle;
        let _ = doc.add_entity(EntityType::BlockEnd(block_end));
        if let Some(record) = doc.block_records.get_mut(&name) {
            record.block_end_handle = end_handle;
        }

        if let Some(EntityType::Dimension(d)) = doc.get_entity_mut(handle) {
            d.base_mut().block_name = name;
            // Baked geometry uses absolute coordinates.
            d.base_mut().insertion_point = Vector3::new(0.0, 0.0, 0.0);
        }
    }
    // A shared picture whose sharers were all rebaked is now unreferenced.
    drop_detached_dimension_blocks(doc);
}

/// Drop baked dimension geometry so the next save regenerates it.
pub fn invalidate_dim_block(doc: &mut Document, handle: Handle) {
    let bn = match doc.get_entity(handle) {
        Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
        _ => return,
    };
    if bn.trim().is_empty() {
        return;
    }
    // Dimension graphics live in an anonymous "*D…" block, normally unique to
    // the one dimension, so it is deleted along with its sub-entities. Guard on
    // the anonymous prefix so a hand-referenced named block is never removed,
    // and keep a block other dimensions still point at.
    if (bn.starts_with("*D") || bn.starts_with("*d"))
        && !shared_dimension_blocks(doc).contains(&bn.to_ascii_uppercase())
    {
        if let Some(rec) = doc.block_records.remove(&bn) {
            let mut owned = rec.entity_handles.clone();
            owned.push(rec.block_entity_handle);
            owned.push(rec.block_end_handle);
            for h in owned {
                if !h.is_null() {
                    doc.remove_entity(h);
                }
            }
        }
    }
    if let Some(EntityType::Dimension(d)) = doc.get_entity_mut(handle) {
        d.base_mut().block_name.clear();
    }
}

// ── Command stub (kept for future interactive selection mode) ───────────────

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::DimensionLinear;

    #[test]
    fn minsert_too_large_to_materialize_is_left_intact() {
        let mut doc = Document::new();
        let mut block = document::tables::BlockRecord::new("B1");
        block.handle = doc.allocate_handle();
        doc.block_records.add(block).unwrap();
        let mut insert = document::entities::Insert::new("B1", Vector3::new(0.0, 0.0, 0.0));
        insert.row_count = u16::MAX;
        insert.column_count = u16::MAX;
        assert!(explode_entity(&EntityType::Insert(Box::new(insert)), &doc).is_empty());
    }

    /// BURST makes a text of a constant attribute. The definition starts where
    /// its tag does; the value, where saving works out.
    #[test]
    fn a_burst_constant_attribute_does_not_start_where_its_tag_did() {
        use document::entities::attribute_definition::HorizontalAlignment;
        let mut doc = Document::new();
        let at = Vector3::new(5.0, 5.0, 0.0);
        let mut number = AttributeDefinition::new("NUMBER".into(), String::new(), "7".into());
        number.flags.constant = true;
        number.horizontal_alignment = HorizontalAlignment::Center;
        number.alignment_point = at;
        number.insertion_point = Vector3::new(1.0, 5.0, 0.0);
        crate::entities::doc_edit::define_block_raw_doc(
            &mut doc,
            "BUBBLE",
            Vector3::ZERO,
            &[EntityType::AttributeDefinition(Box::new(number))],
        );
        let insert = EntityType::Insert(Box::new(document::entities::Insert::new("BUBBLE", Vector3::ZERO)));
        let burst = plan_burst(&[(Handle::new(1), &insert)], &doc);
        let [EntityType::Text(text)] = burst[0].1.as_slice() else {
            panic!("one text: {burst:?}");
        };
        assert_eq!(text.value, "7");
        assert_eq!((text.alignment_point, text.insertion_point), (Some(at), at));
    }

    /// A table comes apart into what it draws: its grid and its texts, turned and
    /// placed with it, with or without a picture block.
    #[test]
    fn a_table_explodes_into_its_lines_and_texts() {
        let mut doc = Document::new();
        let mut table = document::entities::Table::new(Vector3::new(100.0, 50.0, 0.0), 2, 2);
        table.horizontal_direction = Vector3::new(0.0, 1.0, 0.0);
        table.common.layer = "0".into();
        table.common.color = document::types::Color::from_index(3);
        for (row, column, text) in [(0, 0, "A"), (0, 1, "B"), (1, 0, "C")] {
            table.set_cell_text(row, column, text);
        }
        let width: f64 = table.columns.iter().map(|column| column.width).sum();
        let height: f64 = table.rows.iter().map(|row| row.height).sum();
        let handle = doc.add_entity(EntityType::Table(Box::new(table))).unwrap();
        let check = |doc: &Document, case: &str| {
            let pieces = explode_entity(doc.get_entity(handle).unwrap(), doc);
            let mut texts: Vec<_> = pieces
                .iter()
                .filter_map(|piece| match piece {
                    EntityType::MText(text) => Some(text.value.as_str()),
                    _ => None,
                })
                .collect();
            texts.sort_unstable();
            assert_eq!(texts, ["A", "B", "C"], "{case}");
            let ends: Vec<Vector3> = pieces
                .iter()
                .filter_map(|piece| match piece {
                    EntityType::Line(line) => Some([line.start, line.end]),
                    _ => None,
                })
                .flatten()
                .collect();
            // Three lines each way, and not the unseen point of the picture.
            assert_eq!(ends.len(), 12, "{case}");
            // Turned a quarter: its columns run up and its rows to the right.
            let span = |of: fn(&Vector3) -> f64| {
                let values = ends.iter().map(of);
                (values.clone().fold(f64::MAX, f64::min), values.fold(f64::MIN, f64::max))
            };
            let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 1e-9;
            assert!(near(span(|p| p.x), (100.0, 100.0 + height)), "{case}");
            assert!(near(span(|p| p.y), (50.0, 50.0 + width)), "{case}");
            for piece in &pieces {
                assert_eq!(piece.common().color, document::types::Color::from_index(3), "{case}");
                assert!(piece.common().handle.is_null(), "{case}");
            }
        };
        let blocks = doc.block_records.iter().count();
        check(&doc, "from its cells");
        assert_eq!(doc.block_records.iter().count(), blocks);
        assert!(doc.build_table_block(handle, Vec::new()).is_some());
        check(&doc, "from its picture");
    }

    /// A pattern hatch explodes into its pattern lines on the hatch plane,
    /// inside the boundary; a solid fill does not explode.
    #[test]
    fn pattern_hatch_explodes_to_clipped_lines() {
        use document::entities::hatch::{BoundaryEdge, BoundaryPath, HatchPatternLine, LineEdge};
        use document::types::Vector2;
        let mut path = BoundaryPath::new();
        for (s, e) in [((0.0, 0.0), (10.0, 0.0)), ((10.0, 0.0), (10.0, 10.0))]
            .into_iter()
            .chain([((10.0, 10.0), (0.0, 10.0)), ((0.0, 10.0), (0.0, 0.0))])
        {
            path.edges.push(BoundaryEdge::Line(LineEdge {
                start: Vector2::new(s.0, s.1),
                end: Vector2::new(e.0, e.1),
            }));
        }
        let mut hatch = document::entities::Hatch::new();
        hatch.paths.push(path);
        hatch.elevation = 3.0;
        hatch.common.layer = "HATCH".into();
        let doc = Document::new();
        assert!(explode_entity(&EntityType::Hatch(Box::new(hatch.clone())), &doc).is_empty());

        hatch.is_solid = false;
        hatch.pattern.name = "ANSI31".into();
        hatch.pattern.lines = vec![HatchPatternLine {
            angle: std::f64::consts::FRAC_PI_4,
            base_point: Vector2::new(0.0, 0.0),
            offset: Vector2::new(-1.0, 1.0),
            dash_lengths: vec![],
        }];
        let pieces = explode_entity(&EntityType::Hatch(Box::new(hatch)), &doc);
        assert!(pieces.len() > 5);
        for piece in &pieces {
            let EntityType::Line(line) = piece else {
                panic!("hatch exploded into a non-line");
            };
            assert_eq!(line.common.layer, "HATCH");
            for p in [line.start, line.end] {
                assert!((p.z - 3.0).abs() < 1e-9);
                assert!((-1e-6..=10.0 + 1e-6).contains(&p.x));
                assert!((-1e-6..=10.0 + 1e-6).contains(&p.y));
            }
        }
    }

    /// Two loops side by side, the second starting on the first one's edge
    /// (an outer-style fill split along a shared edge): both halves keep
    /// their pattern lines.
    #[test]
    fn pattern_hatch_of_touching_loops_explodes_both_loops() {
        use document::entities::hatch::{
            BoundaryEdge, BoundaryPath, HatchPatternLine, HatchStyleType, LineEdge,
        };
        use document::types::Vector2;
        let square = |y0: f64| {
            let mut path = BoundaryPath::new();
            let corners = [(0.0, y0), (10.0, y0), (10.0, y0 + 10.0), (0.0, y0 + 10.0)];
            for i in 0..4 {
                let (s, e) = (corners[i], corners[(i + 1) % 4]);
                path.edges.push(BoundaryEdge::Line(LineEdge {
                    start: Vector2::new(s.0, s.1),
                    end: Vector2::new(e.0, e.1),
                }));
            }
            path
        };
        let mut hatch = document::entities::Hatch::new();
        hatch.paths = vec![square(0.0), square(10.0)];
        hatch.style = HatchStyleType::Outer;
        hatch.is_solid = false;
        hatch.pattern.name = "LINES".into();
        hatch.pattern.lines = vec![HatchPatternLine {
            angle: 0.0,
            base_point: Vector2::new(0.0, 0.5),
            offset: Vector2::new(0.0, 1.0),
            dash_lengths: vec![],
        }];
        let pieces = explode_entity(&EntityType::Hatch(Box::new(hatch)), &Document::new());
        let ys: Vec<f64> = pieces
            .iter()
            .map(|piece| match piece {
                EntityType::Line(line) => line.start.y,
                _ => panic!("hatch exploded into a non-line"),
            })
            .collect();
        let upper = ys.iter().filter(|y| **y > 10.0).count();
        let lower = ys.iter().filter(|y| **y < 10.0).count();
        assert_eq!((lower, upper), (10, 10), "{ys:?}");
    }

    /// A reference standing at an angle in an unevenly scaled block: no block reference
    /// has that skewed shape, so its objects come out, where they were drawn. At a
    /// right angle, or in an even scale, it stays a reference.
    #[test]
    fn a_nested_block_skewed_by_the_outer_one_explodes_into_its_objects() {
        use document::entities::{Insert, Line};
        let mut doc = Document::new();
        let line = |x: f64, y: f64| {
            EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(x, y, 0.0)))
        };
        let raw = crate::entities::doc_edit::define_block_raw_doc;
        raw(&mut doc, "INNER", Vector3::ZERO, &[line(5.0, 0.0), line(0.0, 3.0)]);
        // One level more: the skew reaches a reference that is itself level.
        let level = EntityType::Insert(Box::new(Insert::new("INNER", Vector3::ZERO)));
        raw(&mut doc, "MIDDLE", Vector3::ZERO, &[level]);
        let ends = |block: &str, turn: f64, scale: f64, columns: u16, doc: &mut Document| {
            let mut nested = Insert::new(block, Vector3::new(3.0, 2.0, 0.0));
            nested.rotation = turn.to_radians();
            nested.column_count = columns;
            nested.column_spacing = 10.0;
            let name = format!("OUTER-{block}-{turn}-{scale}-{columns}");
            raw(doc, &name, Vector3::ZERO, &[EntityType::Insert(Box::new(nested))]);
            let mut outer = Insert::new(&name, Vector3::ZERO);
            outer.set_x_scale(2.0);
            outer.set_y_scale(scale);
            outer.set_z_scale(scale);
            let pieces = explode_entity(&EntityType::Insert(Box::new(outer)), doc);
            pieces
                .iter()
                .map(|piece| match piece {
                    EntityType::Line(line) => Some((line.start, line.end)),
                    EntityType::Insert(_) => None,
                    other => panic!("{other:?}"),
                })
                .collect::<Vec<_>>()
        };
        let (sin, cos) = 30f64.to_radians().sin_cos();
        // Where the outer block, twice as wide, shows a point of the nested one.
        let shown = |x: f64, y: f64| {
            Vector3::new(2.0 * (3.0 + x * cos - y * sin), 2.0 + x * sin + y * cos, 0.0)
        };
        for block in ["INNER", "MIDDLE"] {
            let got = ends(block, 30.0, 1.0, 2, &mut doc);
            let want = [(0.0, 5.0, 0.0), (0.0, 0.0, 3.0), (10.0, 15.0, 0.0), (10.0, 10.0, 3.0)]
                .map(|(from, x, y)| (shown(from, 0.0), shown(x, y)));
            assert_eq!(got.len(), want.len(), "{block}: {got:?}");
            for (got, want) in got.iter().zip(want) {
                let (start, end) = got.expect("a line");
                assert!(
                    start.distance(&want.0) < 1e-9 && end.distance(&want.1) < 1e-9,
                    "{block}: {got:?}, drawn at {want:?}"
                );
            }
            assert_eq!(ends(block, 90.0, 1.0, 1, &mut doc), [None], "at a right angle");
            assert_eq!(ends(block, 30.0, 2.0, 1, &mut doc), [None], "in an even scale");
        }
    }

    /// The attribute values of such a reference stay, as text; a block that may not be
    /// exploded stays a reference.
    #[test]
    fn a_skewed_nested_block_keeps_its_attribute_values() {
        use document::entities::Insert;
        let mut doc = Document::new();
        let raw = crate::entities::doc_edit::define_block_raw_doc;
        let tag = AttributeDefinition::new("NUMBER".into(), String::new(), "?".into());
        raw(&mut doc, "INNER", Vector3::ZERO, &[EntityType::AttributeDefinition(Box::new(tag))]);
        let mut nested = Insert::new("INNER", Vector3::ZERO);
        nested.rotation = 0.5;
        nested.attributes.push(AttributeEntity::new("NUMBER".into(), "7".into()));
        raw(&mut doc, "OUTER", Vector3::ZERO, &[EntityType::Insert(Box::new(nested))]);
        let mut outer = Insert::new("OUTER", Vector3::ZERO);
        outer.set_x_scale(2.0);
        let outer = EntityType::Insert(Box::new(outer));
        let pieces = explode_entity(&outer, &doc);
        let [EntityType::Text(text)] = pieces.as_slice() else {
            panic!("one text: {pieces:?}");
        };
        assert_eq!(text.value, "7");
        doc.block_records.get_mut("INNER").unwrap().explodable = false;
        assert!(matches!(explode_entity(&outer, &doc).as_slice(), [EntityType::Insert(_)]));
    }

    /// EXPLODE resolves ByBlock transparency and linetype on the children it
    /// produces, the same way the render path does, so an exploded entity does
    /// not keep a ByBlock sentinel that nothing downstream resolves.
    #[test]
    fn explode_resolves_byblock_transparency_and_linetype() {
        let mut doc = Document::new();

        let mut block = BlockRecord::new("BYBLOCK_STYLE");
        block.handle = doc.allocate_handle();

        let mut child = document::entities::Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        );
        child.common.color = document::types::Color::ByBlock;
        child.common.transparency = document::types::Transparency::ByBlock;
        child.common.linetype = "ByBlock".to_string();
        let child_handle = doc.add_entity(EntityType::Line(child)).unwrap();
        block.entity_handles.push(child_handle);
        doc.block_records.add(block).unwrap();

        let mut insert =
            document::entities::Insert::new("BYBLOCK_STYLE", Vector3::new(0.0, 0.0, 0.0));
        insert.common.color = document::types::Color::from_index(1);
        insert.common.transparency = document::types::Transparency::new(96);
        insert.common.linetype = "DASHED".to_string();

        let out = explode_entity(&EntityType::Insert(Box::new(insert)), &doc);
        assert_eq!(out.len(), 1, "the block's one child should come out");

        let c = out[0].common();
        assert_eq!(c.color, document::types::Color::from_index(1));
        assert_eq!(
            c.transparency,
            document::types::Transparency::new(96),
            "ByBlock transparency should take the insert's value"
        );
        assert_eq!(
            c.linetype, "DASHED",
            "ByBlock linetype should take the insert's linetype"
        );
    }

    /// A child that already names its own transparency/linetype keeps them;
    /// only the ByBlock sentinel is replaced.
    #[test]
    fn explode_keeps_explicit_child_transparency_and_linetype() {
        let mut doc = Document::new();

        let mut block = BlockRecord::new("EXPLICIT_STYLE");
        block.handle = doc.allocate_handle();

        let mut child = document::entities::Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        );
        child.common.transparency = document::types::Transparency::new(25);
        child.common.linetype = "CONTINUOUS".to_string();
        let child_handle = doc.add_entity(EntityType::Line(child)).unwrap();
        block.entity_handles.push(child_handle);
        doc.block_records.add(block).unwrap();

        let mut insert =
            document::entities::Insert::new("EXPLICIT_STYLE", Vector3::new(0.0, 0.0, 0.0));
        insert.common.transparency = document::types::Transparency::new(96);
        insert.common.linetype = "DASHED".to_string();

        let out = explode_entity(&EntityType::Insert(Box::new(insert)), &doc);
        assert_eq!(out.len(), 1);

        let c = out[0].common();
        assert_eq!(
            c.transparency,
            document::types::Transparency::new(25),
            "an explicit child transparency must survive"
        );
        assert_eq!(
            c.linetype, "CONTINUOUS",
            "an explicit child linetype must survive"
        );
    }

    /// The flag, not an empty definition, decides: the same block with one
    /// line inside explodes when `explodable` is set and stays whole when it
    /// is cleared.
    #[test]
    fn unexplodable_block_is_not_exploded() {
        fn explode_once(explodable: bool) -> Vec<EntityType> {
            let mut doc = Document::new();
            let mut block = document::tables::BlockRecord::new("NO_EXPLODE");
            block.handle = doc.allocate_handle();
            block.explodable = explodable;
            let child = doc
                .add_entity(EntityType::Line(document::entities::Line::from_points(
                    Vector3::new(0.0, 0.0, 0.0),
                    Vector3::new(10.0, 0.0, 0.0),
                )))
                .unwrap();
            block.entity_handles.push(child);
            doc.block_records.add(block).unwrap();

            let insert = document::entities::Insert::new("NO_EXPLODE", Vector3::new(0.0, 0.0, 0.0));
            explode_entity(&EntityType::Insert(Box::new(insert)), &doc)
        }

        assert_eq!(
            explode_once(true).len(),
            1,
            "the definition holds one line, so an explodable block has something to give"
        );
        assert!(
            explode_once(false).is_empty(),
            "clearing the flag is what stops the explosion"
        );
    }

    /// A dimension created without a geometry block gets a real `*D` block on
    /// bake, its `block_name` resolves to that block, and a second bake is a
    /// no-op (already has a valid block).
    #[test]
    fn bakes_block_for_blockless_dimension_and_is_idempotent() {
        let mut doc = Document::new();

        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 5.0, 0.0);
        d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        // block_name is left empty — exactly what OCS-created dimensions carry.
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();

        bake_dimension_blocks(&mut doc);

        let block_name = match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        assert!(!block_name.trim().is_empty(), "block_name should be set");
        assert!(
            doc.block_records.get(&block_name).is_some(),
            "baked block must exist in the block table"
        );

        // Second pass must not create another block for the same dimension.
        let before = doc.block_records.len();
        bake_dimension_blocks(&mut doc);
        assert_eq!(
            doc.block_records.len(),
            before,
            "a dimension that already owns a block must not be re-baked"
        );
    }

    /// An annotative dimension's saved picture is drawn at its scale (text =
    /// DIMTXT × 100 at 1:100, in any drawing units), and a picture saved at
    /// 1:1 by an earlier version is not drawn: the dimension is rebuilt
    /// (#2457, #2542).
    #[test]
    fn annotative_dimension_picture_follows_its_scale() {
        let mut doc = Document::new();
        doc.header.insertion_units = 6; // metres
        let mut style = document::tables::DimStyle::new("ANNO");
        style.annotative = true;
        style.dimscale = 0.0;
        style.dimtxt = 2.5;
        doc.dim_styles.add(style).unwrap();
        let scale = doc.allocate_handle();
        let mut scale_object = document::objects::Scale::new("1:100", 1.0, 100.0);
        scale_object.handle = scale;
        doc.objects.insert(scale, document::objects::ObjectType::Scale(scale_object));
        doc.header.current_annotation_scale = "1:100".into();

        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 5.0, 0.0);
        d.base.style_name = "ANNO".into();
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();
        crate::scene::annotative::set_entity_annotative(&mut doc, handle, true);
        assert!(crate::entities::annotative::create_annotation_context(&mut doc, handle, scale));

        bake_dimension_blocks(&mut doc);
        let block = match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        let text_height = |doc: &Document| {
            let record = doc.block_records.get(&block).unwrap();
            record
                .entity_handles
                .iter()
                .find_map(|h| match doc.get_entity(*h) {
                    Some(EntityType::Text(t)) => Some(t.height),
                    Some(EntityType::MText(t)) => Some(t.height),
                    _ => None,
                })
                .unwrap()
        };
        assert!((text_height(&doc) - 250.0).abs() < 1e-6, "picture text {}", text_height(&doc));
        let entity = doc.get_entity(handle).unwrap().clone();
        let drawn = |doc: &Document| {
            crate::entities::block_ref::entity_render_block_uses(doc, &entity, 100.0)
                .iter()
                .any(|u| u.active)
        };
        assert!(drawn(&doc), "a picture at its scale is drawn");

        // A picture saved at 1:1 (text 2.5) is rebuilt instead.
        let record = doc.block_records.get(&block).unwrap().clone();
        for h in &record.entity_handles {
            match doc.get_entity_mut(*h) {
                Some(EntityType::Text(t)) => t.height = 2.5,
                Some(EntityType::MText(t)) => t.height = 2.5,
                _ => {}
            }
        }
        assert!(!drawn(&doc), "a picture at 1:1 is not drawn");
    }

    /// A dimension with a scale representation drawn by a block nothing else
    /// names, as a second annotation scale of a saved drawing has.
    fn dimension_with_represented_block(doc: &mut Document) -> Handle {
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 5.0, 0.0);
        d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();
        bake_dimension_blocks(doc);

        let block = doc.allocate_handle();
        let mut record = document::tables::BlockRecord::new("*D2");
        record.handle = block;
        doc.block_records.add(record).unwrap();

        let scale = doc.allocate_handle();
        let mut scale_object = document::objects::Scale::new("1:100", 1.0, 100.0);
        scale_object.handle = scale;
        doc.objects
            .insert(scale, document::objects::ObjectType::Scale(scale_object));
        assert!(crate::entities::annotative::create_annotation_context(
            doc, handle, scale
        ));
        for object in doc.objects.values_mut() {
            if let document::objects::ObjectType::ObjectContextData(leaf) = object {
                if let document::objects::ObjectContextKind::Dim(context) = &mut leaf.kind {
                    if leaf.scale == scale {
                        context.block = block;
                    }
                }
            }
        }
        handle
    }

    #[test]
    fn baking_keeps_the_block_of_a_scale_representation() {
        let mut doc = Document::new();
        dimension_with_represented_block(&mut doc);
        bake_dimension_blocks(&mut doc);
        assert!(doc.block_records.get("*D2").is_some());
    }

    #[test]
    fn a_saved_scale_representation_names_its_block() {
        let mut doc = Document::new();
        dimension_with_represented_block(&mut doc);
        let bytes = crate::io::save_to_bytes(&doc, "dxf", doc.version).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        let names: Vec<&str> = (1..lines.len())
            .filter(|&at| lines[at].ends_with("OBJECTCONTEXTDATA_CLASS") && lines[at - 1] == "0")
            .filter_map(|start| {
                (start + 1..lines.len() - 1)
                    .step_by(2)
                    .take_while(|&code| lines[code] != "0")
                    .find(|&code| lines[code] == "2")
                    .map(|code| lines[code + 1])
            })
            .collect();
        assert!(names.contains(&"*D2"), "{names:?}");
    }

    #[test]
    fn baking_still_drops_a_dimension_block_nothing_refers_to() {
        let mut doc = Document::new();
        dimension_with_represented_block(&mut doc);
        let mut record = document::tables::BlockRecord::new("*D3");
        record.handle = doc.allocate_handle();
        doc.block_records.add(record).unwrap();
        bake_dimension_blocks(&mut doc);
        assert!(doc.block_records.get("*D3").is_none());
    }

    #[test]
    fn a_baked_dimension_block_ends_after_its_body() {
        let mut doc = Document::new();
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 5.0, 0.0);
        d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();

        bake_dimension_blocks(&mut doc);

        let block_name = match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        let record = doc
            .block_records
            .get(&block_name)
            .expect("the baked block exists");
        let marker = record.block_entity_handle.value();
        let end = record.block_end_handle.value();
        let body: Vec<_> = record
            .entity_handles
            .iter()
            .map(|handle| handle.value())
            .collect();
        assert!(
            body.iter().all(|handle| *handle > marker),
            "body handles follow the BLOCK marker: {body:?}"
        );
        assert!(
            end > *body.iter().max().expect("the baked block has geometry"),
            "the ENDBLK handle follows the body: marker {marker}, body {body:?}, end {end}"
        );
    }

    /// Baking a blockless dimension resets its group-12 insertion point to the
    /// origin. OCS's commands seed it with the text anchor; left non-zero, a
    /// reader that positions the absolute-WCS block by that point draws the
    /// dimension shifted. Regression test for #181.
    #[test]
    fn bake_zeroes_insertion_point() {
        let mut doc = Document::new();

        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 5.0, 0.0);
        d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        // Exactly what OCS-created dimensions carry: insertion == text anchor.
        d.base.insertion_point = d.base.text_middle_point;
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();

        bake_dimension_blocks(&mut doc);

        let ins = match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().insertion_point,
            _ => panic!("dimension missing"),
        };
        assert_eq!(
            ins,
            Vector3::new(0.0, 0.0, 0.0),
            "baked dimension must carry a zero insertion point (#181)"
        );
    }

    /// Invalidating a baked dimension removes its `*D` block record AND the
    /// sub-entities it owned (no orphans), and clears `block_name` so the next
    /// save re-bakes a fresh block. Guards the stale-export fix for #181.
    #[test]
    fn invalidate_removes_block_and_leaves_no_orphan() {
        let mut doc = Document::new();

        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 5.0, 0.0);
        d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();

        bake_dimension_blocks(&mut doc);
        let block_name = match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        assert!(!block_name.trim().is_empty());
        let owned: Vec<Handle> = doc
            .block_records
            .get(&block_name)
            .unwrap()
            .entity_handles
            .clone();
        assert!(!owned.is_empty(), "baked block should own sub-entities");

        invalidate_dim_block(&mut doc, handle);

        // block_name cleared → the dimension is pending again.
        match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => {
                assert!(
                    d.base().block_name.trim().is_empty(),
                    "block_name must be cleared"
                );
            }
            _ => panic!("dimension missing"),
        }
        // Block record gone.
        assert!(
            doc.block_records.get(&block_name).is_none(),
            "stale block record must be removed"
        );
        // No orphaned sub-entities left behind.
        for h in owned {
            assert!(
                doc.get_entity(h).is_none(),
                "sub-entity {h:?} of the dropped block leaked"
            );
        }

        // A fresh bake re-creates a block, so the round-trip stays valid.
        bake_dimension_blocks(&mut doc);
        let rebaked = match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        assert!(
            !rebaked.trim().is_empty(),
            "re-bake must assign a new block"
        );
    }

    // Collect the line segments baked into the dimension's `*D` block.
    fn baked_segments(doc: &Document, block_name: &str) -> Vec<(Vector3, Vector3)> {
        let rec = doc.block_records.get(block_name).expect("block record");
        doc.entities()
            .filter_map(|e| match e {
                EntityType::Line(l) if l.common.owner_handle == rec.handle => {
                    Some((l.start, l.end))
                }
                _ => None,
            })
            .collect()
    }

    // A horizontal (rotation = 0) linear dimension whose two measured points sit
    // at *different* heights must still bake a level dimension line — both
    // extension origins project onto the same line. Regression test for #181,
    // where a shared offset tilted the dimension line.
    #[test]
    fn dimension_line_pieces_join_only_where_nothing_breaks_them() {
        let p = |x: f32, y: f32| [x, y, 0.0];
        // Halves built toward the middle, from each end.
        assert_eq!(
            super::join_collinear(vec![(p(0.0, 3.0), p(5.0, 3.0)), (p(10.0, 3.0), p(5.0, 3.0))]),
            vec![(p(0.0, 3.0), p(10.0, 3.0))]
        );
        // A gap left for the text stays.
        let gap = vec![(p(0.0, 3.0), p(4.0, 3.0)), (p(6.0, 3.0), p(10.0, 3.0))];
        assert_eq!(super::join_collinear(gap.clone()), gap);
        // A corner, as at a jog, stays.
        let corner = vec![(p(0.0, 0.0), p(5.0, 0.0)), (p(5.0, 0.0), p(6.0, 1.0))];
        assert_eq!(super::join_collinear(corner.clone()), corner);
    }

    #[test]
    fn linear_dim_line_stays_level_over_sloped_points() {
        let mut doc = Document::new();
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 5.0, 0.0));
        d.rotation = 0.0;
        d.definition_point = Vector3::new(0.0, 8.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();
        bake_dimension_blocks(&mut doc);
        let name = match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        // The dimension line is the level pieces (text centred on it, as
        // DIMTAD 0 puts it, leaves a gap): together they span both x extents
        // at the definition-point level (y = 8).
        let pieces: Vec<_> = baked_segments(&doc, &name)
            .into_iter()
            .filter(|(a, b)| (a.y - b.y).abs() < 1e-6)
            .collect();
        let lo = pieces.iter().map(|(a, b)| a.x.min(b.x)).fold(f64::INFINITY, f64::min);
        let hi = pieces.iter().map(|(a, b)| a.x.max(b.x)).fold(f64::NEG_INFINITY, f64::max);
        assert!(lo.abs() < 1e-6 && (hi - 10.0).abs() < 1e-6, "dimension line segment from 0 to 10, got {pieces:?}");
        assert!(
            pieces.iter().all(|(a, _)| (a.y - 8.0).abs() < 1e-6),
            "dimension line must be level at y=8, got {pieces:?}"
        );
    }

    // A linear dimension bakes closed FILLED arrowheads (SOLID entities), not
    // generic open strokes — so a saved+reloaded dim keeps the style's arrow
    // type. (Default style: DIMTSZ=0 -> arrows, two of them.)
    #[test]
    fn linear_dim_bakes_filled_arrowheads() {
        let mut doc = Document::new();
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 5.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();
        bake_dimension_blocks(&mut doc);
        let name = match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        let rec = doc.block_records.get(&name).expect("block");
        let solids = doc
            .entities()
            .filter(|e| matches!(e, EntityType::Solid(s) if s.common.owner_handle == rec.handle))
            .count();
        assert_eq!(
            solids, 2,
            "expected 2 filled (SOLID) arrowheads, got {solids}"
        );
    }

    /// The deviations of DIMTOL are in the saved picture, as they are on
    /// screen, from the style and from an override (#5854).
    #[test]
    fn a_tolerance_is_baked_beside_the_measurement() {
        use document::xdata::XDataValue::{Integer16, Real};
        for overridden in [false, true] {
            let mut doc = Document::new();
            let mut dim = document::entities::DimensionLinear::new(
                Vector3::ZERO,
                Vector3::new(40.0, 0.0, 0.0),
            );
            dim.definition_point = Vector3::new(40.0, 10.0, 0.0);
            dim.base.text_middle_point = Vector3::new(20.0, 10.0, 0.0);
            dim.base.actual_measurement = 40.0;
            if overridden {
                for (code, value) in [(71, Integer16(1)), (47, Real(0.0)), (48, Real(0.03))] {
                    crate::entities::dim_override::set_on_common(
                        &mut dim.base.common,
                        code,
                        Some(value),
                    );
                }
            } else {
                let name = dim.base.style_name.clone();
                let style = doc.dim_styles.get_mut(&name).expect("the dimension's style");
                (style.dimtol, style.dimtp, style.dimtm) = (true, 0.0, 0.03);
            }
            let texts: Vec<String> = explode_dimension(&Dimension::Linear(dim), &doc)
                .into_iter()
                .filter_map(|entity| match entity {
                    EntityType::Text(text) => Some(text.value),
                    EntityType::MText(text) => Some(text.value.clone()),
                    _ => None,
                })
                .collect();
            assert_eq!(texts.len(), 2, "{texts:?}");
            assert!(texts[0].starts_with("\\A1;40") && texts[1].contains("03"), "{texts:?}");
        }
    }

    // An angular dimension must bake its swept ARC (not just two rays), else a
    // saved+reloaded angular dim collapses to a V. The block should carry the
    // two extension lines and a true arc, whatever chords the layout has.
    #[test]
    fn angular_dim_bakes_an_arc() {
        use document::entities::DimensionAngular3Pt;
        let mut doc = Document::new();
        let mut d = DimensionAngular3Pt::new(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
            Vector3::new(0.0, 10.0, 0.0),
        );
        d.definition_point = Vector3::new(5.0, 5.0, 0.0); // arc location
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Angular3Pt(d))))
            .unwrap();
        bake_dimension_blocks(&mut doc);
        let name = match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        let rec = doc.block_records.get(&name).expect("block");
        let arcs: Vec<_> = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Arc(arc) if arc.common.owner_handle == rec.handle => Some(arc),
                _ => None,
            })
            .collect();
        assert!(!arcs.is_empty());
        for arc in arcs {
            assert_eq!((arc.center, arc.radius), (Vector3::ZERO, 50.0_f64.sqrt()));
            assert!(arc.start_angle > 0.0 && arc.end_angle < std::f64::consts::FRAC_PI_2);
        }
        assert!(baked_segments(&doc, &name).len() <= 2, "chords left in the block");
    }

    #[test]
    fn two_line_angular_limits_survive_dxf_save_and_reopen() {
        let mut doc = Document::new();
        let style = doc.dim_styles.get_mut("Standard").unwrap();
        style.dimlim = true;
        style.dimtp = 1.0;
        style.dimtm = 2.0;
        style.dimadec = 0;
        style.dimtad = 0;
        style.dimtix = true;
        style.dimtxt = 0.4;
        style.dimasz = 0.2;
        style.dimexo = 0.25;
        style.dimexe = 0.75;
        let vertex = Vector3::new(1_000_000.125, 4_000_000.375, 0.0);
        let on_ray = |degrees: f64, radius: f64| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            vertex + Vector3::new(radius * cos, radius * sin, 0.0)
        };
        let mut angular = document::entities::DimensionAngular2Ln::new(
            vertex,
            on_ray(0.0, 2.0),
            on_ray(45.0, 3.0),
        );
        angular.base.definition_point = angular.definition_point;
        angular.dimension_arc = on_ray(22.5, 8.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Angular2Ln(
                angular,
            ))))
            .unwrap();
        let file = tempfile::Builder::new()
            .suffix(".dxf")
            .tempfile()
            .unwrap()
            .into_temp_path();
        crate::io::save_as_version(&doc, &file, document::DxfVersion::AC1024).unwrap();
        let loaded = crate::io::load_file(&file).unwrap();
        let Some(EntityType::Dimension(dim)) = loaded.get_entity(handle) else {
            panic!("missing reopened angular dimension");
        };
        let block = &dim.base().block_name;
        let owner = loaded.block_records.get(block).unwrap().handle;
        let parts = || {
            loaded
                .entities()
                .filter(|e| e.common().owner_handle == owner)
        };
        assert_eq!(
            parts()
                .filter(|e| matches!(e, EntityType::Solid(_)))
                .count(),
            2
        );
        let label = parts()
            .find_map(|e| match e {
                EntityType::MText(t) => Some(t),
                _ => None,
            })
            .expect("stacked limits");
        assert!(
            label.value.contains("46") && label.value.contains("43") && label.value.contains("\\S")
        );
        assert!(
            label.insertion_point.distance(&on_ray(22.5, 8.0)) < 1e-4,
            "label drifted from the middle of its arc"
        );
        let lines = baked_segments(&loaded, block);
        for (angle, length) in [(0.0, 2.0), (45.0, 3.0)] {
            assert!(
                lines
                    .iter()
                    .any(|(a, b)| a.distance(&on_ray(angle, length + 0.25)) < 1e-4
                        && b.distance(&on_ray(angle, 8.75)) < 1e-4),
                "missing extension gap or overhang at {angle} degrees"
            );
        }
        // The arc remains on both sides of the text, with a gap at its centre.
        let mut arcs: Vec<_> = parts()
            .filter_map(|e| match e {
                EntityType::Arc(a) => Some((a.start_angle.to_degrees(), a.end_angle.to_degrees(), a)),
                _ => None,
            })
            .collect();
        arcs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let [(from, gap, first), (resume, to, _)] = arcs[..] else {
            panic!("one arc on each side of the label: {arcs:?}");
        };
        assert!(first.center.distance(&vertex) < 1e-9 && (first.radius - 8.0).abs() < 1e-9);
        // It ends where the arrows begin.
        assert!(from > 0.1 && to < 44.9, "{from} {to}");
        for edge in [gap, resume] {
            assert!(on_ray(edge, 8.0).distance(&label.insertion_point) > 0.15, "arc crosses the limits");
        }
        assert!(gap < 22.5 && resume > 22.5);
        // The points it was made from, on the layer that does not plot.
        let points: Vec<_> = parts().filter(|e| matches!(e, EntityType::Point(_))).collect();
        assert!(points.len() >= 4 && points.iter().all(|p| p.common().layer == "Defpoints"));
        assert!(loaded.layers.get("Defpoints").is_some_and(|layer| !layer.is_plottable));
    }

    #[test]
    fn two_line_angular_covered_side_preserves_other_extension_linetype() {
        let mut doc = Document::new();
        let mut linetype = document::tables::LineType::new("SecondExtension");
        linetype.handle = doc.allocate_handle();
        let style_handle = linetype.handle;
        doc.line_types.add(linetype).unwrap();
        let style = doc.dim_styles.get_mut("Standard").unwrap();
        style.dimltex2_handle = style_handle;
        style.dimexo = 0.25;
        style.dimexe = 0.5;
        let mut angular = document::entities::DimensionAngular2Ln::new(
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
            Vector3::new(0.0, 2.0, 0.0),
        );
        angular.dimension_arc = Vector3::new(3.0, 4.0, 0.0);
        let parts = explode_dimension(&Dimension::Angular2Ln(angular), &doc);
        let lines: Vec<_> = parts
            .iter()
            .filter_map(|part| match part {
                EntityType::Line(line) => Some(line),
                _ => None,
            })
            .collect();
        // The arc at radius five crosses the horizontal measured segment.
        assert!(!lines.iter().any(|line| line.start.y.abs() < 1e-5
            && line.end.y.abs() < 1e-5
            && line.start.distance(&line.end) > 1.0));
        let extension = lines
            .iter()
            .find(|line| {
                line.start.distance(&Vector3::new(0.0, 2.25, 0.0)) < 1e-5
                    && line.end.distance(&Vector3::new(0.0, 5.5, 0.0)) < 1e-5
            })
            .unwrap();
        assert_eq!(extension.common.linetype_handle, Some(style_handle));
    }

    #[test]
    fn moved_diameter_leader_survives_dxf_save_and_reopen() {
        let mut doc = Document::new();
        let style = doc.dim_styles.get_mut("Standard").unwrap();
        style.dimtmove = 1;
        style.dimtofl = false;
        style.dimtoh = true;
        style.dimtad = 0;
        style.dimasz = 0.15;
        style.dimtxt = 0.1;
        let tip = Vector3::new(1.0, 0.0, 0.0);
        let elbow = Vector3::new(3.0, 2.0, 0.0);
        let mut d = document::entities::DimensionDiameter::new(tip, Vector3::new(-1.0, 0.0, 0.0));
        d.base.text_user_positioned = true;
        d.base.text_middle_point = elbow;
        d.leader_length = 0.0;
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Diameter(d))))
            .unwrap();

        let path =
            std::env::temp_dir().join(format!("ocs_diameter_leader_{}.dxf", std::process::id()));
        crate::io::save_as_version(&doc, &path, document::DxfVersion::AC1024).expect("save DXF");
        let loaded = crate::io::load_file(&path).expect("reopen DXF");
        let _ = std::fs::remove_file(path);
        let Some(EntityType::Dimension(d)) = loaded.get_entity(handle) else {
            panic!("diameter dimension missing after reopen");
        };
        let block = &d.base().block_name;
        // The filled arrow also has outline strokes, all within one arrow length of the tip.
        let lines: Vec<_> = baked_segments(&loaded, block).into_iter()
            .filter(|(a, b)| a.distance(&tip) > 0.2 || b.distance(&tip) > 0.2)
            .collect();
        let has_segment = |start: Vector3, end: Vector3| {
            lines
                .iter()
                .any(|(a, b)| a.distance(&start) < 1e-5 && b.distance(&end) < 1e-5)
        };
        assert!(
            has_segment(tip, elbow),
            "missing rim-to-elbow leader: {lines:?}"
        );
        assert!(
            has_segment(elbow, Vector3::new(3.15, 2.0, 0.0)),
            "missing horizontal landing"
        );
        assert_eq!(lines.len(), 2, "unexpected chord, stub or duplicate leader");
        let owner = loaded.block_records.get(block).unwrap().handle;
        let arrows = loaded
            .entities()
            .filter(|e| matches!(e, EntityType::Solid(s) if s.common.owner_handle == owner));
        assert_eq!(arrows.count(), 1, "only the near side gets an arrow");
    }

    /// A drawing with imperial dimension sizes and horizontal, centred text.
    fn imperial_dimension_document() -> Document {
        let mut doc = Document::new();
        let style = doc.dim_styles.get_mut("Standard").unwrap();
        style.dimasz = 0.18;
        style.dimtxt = 0.18;
        style.dimgap = 0.09;
        style.dimtih = true;
        style.dimtoh = true;
        style.dimtad = 0;
        style.dimdec = 2;
        doc
    }

    /// Saves `doc` as DXF, reopens it and returns the line segments and the
    /// arrowhead centroids of the picture saved for dimension `handle`.
    fn reopened_picture(
        doc: &Document,
        handle: Handle,
        name: &str,
    ) -> (Vec<(Vector3, Vector3)>, Vec<Vector3>) {
        let path = std::env::temp_dir().join(format!("ocs_{name}_{}.dxf", std::process::id()));
        crate::io::save_as_version(doc, &path, document::DxfVersion::AC1024).expect("save DXF");
        let loaded = crate::io::load_file(&path).expect("reopen DXF");
        let _ = std::fs::remove_file(path);
        let Some(EntityType::Dimension(d)) = loaded.get_entity(handle) else {
            panic!("dimension missing after reopen");
        };
        let block = &d.base().block_name;
        let owner = loaded.block_records.get(block).expect("picture block").handle;
        let arrows = loaded
            .entities()
            .filter_map(|e| match e {
                EntityType::Solid(s) if s.common.owner_handle == owner => Some(Vector3::new(
                    (s.first_corner.x + s.second_corner.x + s.third_corner.x) / 3.0,
                    (s.first_corner.y + s.second_corner.y + s.third_corner.y) / 3.0,
                    0.0,
                )),
                _ => None,
            })
            .collect();
        (baked_segments(&loaded, block), arrows)
    }

    #[test]
    fn radius_leader_outside_the_arc_survives_dxf_save_and_reopen() {
        let mut doc = imperial_dimension_document();
        let center = Vector3::new(0.0, 0.0, 0.0);
        let rim = Vector3::new(2.0_f64.sqrt(), 2.0_f64.sqrt(), 0.0);
        let mut d = document::entities::DimensionRadius::new(center, rim);
        d.base.text_user_positioned = true;
        d.base.text_middle_point = Vector3::new(4.0, 3.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Radius(d))))
            .unwrap();

        let (lines, arrows) = reopened_picture(&doc, handle, "radius_leader");
        assert!(
            !lines
                .iter()
                .any(|(a, b)| a.distance(&center) < 1e-5 || b.distance(&center) < 1e-5),
            "text outside the arc leaves no line to the centre: {lines:?}"
        );
        assert_eq!(arrows.len(), 1);
        assert!(
            arrows[0].distance(&center) > 2.0,
            "the arrowhead's body is outside the arc, toward the text: {arrows:?}"
        );
        assert!(
            lines.iter().any(|(a, b)| {
                (a.y - b.y).abs() < 1e-5 && (a.x - b.x).abs() > 0.1 && a.distance(&rim) > 0.5
            }),
            "missing the horizontal landing at the text: {lines:?}"
        );
    }

    #[test]
    fn linear_arrows_outside_the_text_survive_dxf_save_and_reopen() {
        let mut doc = imperial_dimension_document();
        // Room for the text or for the arrowheads between the extension
        // lines, not for both.
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(0.8, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 1.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();

        let (_, arrows) = reopened_picture(&doc, handle, "linear_arrows");
        assert_eq!(arrows.len(), 2);
        assert!(
            arrows.iter().all(|arrow| arrow.x < 0.0 || arrow.x > 0.8),
            "the arrowheads stay outside the extension lines: {arrows:?}"
        );
    }

    /// Whether the arrowheads fit goes by the width the text is drawn with, not
    /// by its number of characters (#4367).
    #[test]
    fn linear_arrows_stay_inside_beside_a_narrow_text() {
        let mut doc = imperial_dimension_document();
        doc.text_styles.get_mut("Standard").unwrap().width_factor = 0.3;
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 1.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();

        let (_, arrows) = reopened_picture(&doc, handle, "linear_narrow_text");
        assert_eq!(arrows.len(), 2);
        assert!(
            arrows.iter().all(|arrow| arrow.x > 0.0 && arrow.x < 1.0),
            "the arrowheads stay between the extension lines: {arrows:?}"
        );
    }

    /// A tick block with a stroke in a colour of its own keeps that colour on
    /// the screen, in the plot pen and in the saved picture (#4367).
    #[test]
    fn a_dimension_arrow_block_keeps_the_colours_of_its_members() {
        use document::types::Color;
        let mut doc = imperial_dimension_document();
        let stroke = |colour, x: f64, y: f64| {
            let mut line = LineEnt::from_coords(-x, -y, 0.0, x, y, 0.0);
            line.common.color = colour;
            EntityType::Line(line)
        };
        crate::entities::doc_edit::define_block_raw_doc(
            &mut doc,
            "TICK",
            Vector3::ZERO,
            &[stroke(Color::Index(6), 0.25, 0.25), stroke(Color::ByBlock, 0.0, 0.5)],
        );
        let tick = doc.block_records.get("TICK").unwrap().handle;
        doc.dim_styles.get_mut("Standard").unwrap().dimblk = tick;
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(9.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 1.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();

        let entity = doc.get_entity(handle).unwrap().clone();
        let wires = crate::scene::convert::tess::tessellate_entity(
            &doc,
            &Default::default(),
            None,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            None,
            &entity,
            None,
            None,
            None,
            None,
            &Default::default(),
            Default::default(),
        );
        let own: Vec<_> = wires.iter().filter(|wire| wire.aci == 6).collect();
        assert_eq!(own.len(), 2, "one stroke at each end in its own pen");
        assert!(own.iter().all(|wire| wire.color[..3] == [1.0, 0.0, 1.0]));

        let EntityType::Dimension(dimension) = &entity else { unreachable!() };
        let pieces = explode_dimension(dimension, &doc);
        let slanted: Vec<_> = pieces
            .iter()
            .filter_map(|piece| match piece {
                EntityType::Line(line) if (line.end.x - line.start.x).abs() > 1e-6
                    && (line.end.y - line.start.y).abs() > 1e-6 => Some(line.common.color),
                _ => None,
            })
            .collect();
        assert_eq!(slanted, [Color::Index(6); 2]);
    }

    #[test]
    fn linear_line_to_text_beside_it_survives_dxf_save_and_reopen() {
        let mut doc = imperial_dimension_document();
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(0.8, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 1.0, 0.0);
        d.base.text_user_positioned = true;
        d.base.text_middle_point = Vector3::new(2.0, 1.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();

        let (lines, _) = reopened_picture(&doc, handle, "linear_text_beside");
        let second_extension = Vector3::new(0.8, 1.0, 0.0);
        assert!(
            lines.iter().any(|(a, b)| {
                a.distance(&second_extension) < 1e-5 && (b.y - 1.0).abs() < 1e-5 && b.x > 1.3
            }),
            "the dimension line runs on from the extension line to the text: {lines:?}"
        );
    }

    /// Whether every arrowhead lies outside the angle from the X axis to
    /// `degrees`, about the origin.
    fn arrowheads_outside_the_angle(arrows: &[Vector3], degrees: f64) -> bool {
        arrows.iter().all(|arrow| {
            let angle = arrow.y.atan2(arrow.x).to_degrees();
            angle < 0.0 || angle > degrees
        })
    }

    #[test]
    fn three_point_angular_arrows_outside_a_narrow_angle_survive_dxf_save_and_reopen() {
        use document::entities::DimensionAngular3Pt;
        let mut doc = imperial_dimension_document();
        // A 10 degree arc of radius 1 is shorter than its two arrowheads.
        let (sin, cos) = 10.0_f64.to_radians().sin_cos();
        let mut d = DimensionAngular3Pt::new(
            Vector3::ZERO,
            Vector3::new(1.0, 0.0, 0.0),
            Vector3::new(cos, sin, 0.0),
        );
        let (sin, cos) = 5.0_f64.to_radians().sin_cos();
        d.definition_point = Vector3::new(cos, sin, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Angular3Pt(d))))
            .unwrap();

        let (_, arrows) = reopened_picture(&doc, handle, "angular_arrows");
        assert_eq!(arrows.len(), 2);
        assert!(
            arrowheads_outside_the_angle(&arrows, 10.0),
            "the arrowheads stay outside the angle: {arrows:?}"
        );
    }

    #[test]
    fn arc_length_arrows_outside_a_short_arc_survive_dxf_save_and_reopen() {
        let mut doc = imperial_dimension_document();
        let (sin, cos) = 10.0_f64.to_radians().sin_cos();
        let (mid_sin, mid_cos) = 5.0_f64.to_radians().sin_cos();
        let d = document::entities::DimensionArc {
            center_point: Vector3::ZERO,
            first_extension_point: Vector3::new(1.0, 0.0, 0.0),
            second_extension_point: Vector3::new(cos, sin, 0.0),
            definition_point: Vector3::new(1.2 * mid_cos, 1.2 * mid_sin, 0.0),
            arc_start_parameter: 0.0,
            arc_end_parameter: 10.0_f64.to_radians(),
            ..Default::default()
        };
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Arc(d))))
            .unwrap();

        let (_, arrows) = reopened_picture(&doc, handle, "arc_length_arrows");
        assert_eq!(arrows.len(), 2);
        assert!(
            arrowheads_outside_the_angle(&arrows, 10.0),
            "the arrowheads stay outside the arc: {arrows:?}"
        );
    }

    #[test]
    fn linear_jog_survives_dxf_save_and_reopen() {
        use document::xdata::{ExtendedDataRecord, XDataValue};
        let mut doc = imperial_dimension_document();
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(6.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 1.0, 0.0);
        let mut jog = ExtendedDataRecord::new("ACAD_DSTYLE_DIMJAG_POSITION");
        for value in [
            XDataValue::Integer16(387),
            XDataValue::Integer16(3),
            XDataValue::Integer16(389),
            XDataValue::Point3D(Vector3::new(1.0, 1.0, 0.0)),
        ] {
            jog.add_value(value);
        }
        d.base.common.extended_data.add_record(jog);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();

        let (lines, _) = reopened_picture(&doc, handle, "linear_jog");
        assert!(
            lines.iter().any(|(a, b)| {
                (a.x - b.x).abs() > 1e-3 && (a.y - b.y).abs() > 1e-3 && a.x > 0.3 && a.x < 1.7
            }),
            "the jog's slanted stroke is in the dimension line: {lines:?}"
        );
    }

    // Diameter endpoints stay equidistant from the circle center.
    #[test]
    fn diameter_dim_bakes_through_center() {
        use document::entities::DimensionDiameter;
        let mut doc = Document::new();
        let center = Vector3::new(3.0, 4.0, 0.0);
        let edge = Vector3::new(8.0, 4.0, 0.0); // radius 5 along +x
        let far = Vector3::new(-2.0, 4.0, 0.0);
        let mut d = DimensionDiameter::new(edge, far);
        d.base.text_middle_point = Vector3::new(3.0, 9.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Diameter(d))))
            .unwrap();
        bake_dimension_blocks(&mut doc);
        let name = match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        // Each suppressible half must join an endpoint to the circle centre.
        let segments = baked_segments(&doc, &name);
        let connects = |expected: Vector3| {
            segments.iter().any(|(a, b)| {
                let near = |p: &Vector3, q: &Vector3| {
                    (p.x - q.x).abs() < 1e-6 && (p.y - q.y).abs() < 1e-6 && (p.z - q.z).abs() < 1e-6
                };
                (near(a, &expected) && near(b, &center)) || (near(b, &expected) && near(a, &center))
            })
        };
        assert!(connects(edge), "near diameter half missing");
        assert!(connects(far), "far diameter half missing");
    }

    // A rotated linear dimension uses `rotation` directly (radians). Before the
    // fix `to_radians()` shrank a 90° dim to ~1.57°, baking a nearly-horizontal
    // line instead of a vertical one.
    #[test]
    fn rotated_linear_dim_bakes_at_its_angle() {
        let mut doc = Document::new();
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(0.0, 10.0, 0.0));
        d.rotation = std::f64::consts::FRAC_PI_2; // 90°, vertical dimension line
        d.definition_point = Vector3::new(8.0, 0.0, 0.0);
        let handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();
        bake_dimension_blocks(&mut doc);
        let name = match doc.get_entity(handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        // The dimension line's vertical pieces (DIMTAD 0 leaves a gap for
        // the text) span both y extents and stand at x = 8.
        let pieces: Vec<_> = baked_segments(&doc, &name)
            .into_iter()
            .filter(|(a, b)| (a.x - b.x).abs() < 1e-6)
            .collect();
        let lo = pieces.iter().map(|(a, b)| a.y.min(b.y)).fold(f64::INFINITY, f64::min);
        let hi = pieces.iter().map(|(a, b)| a.y.max(b.y)).fold(f64::NEG_INFINITY, f64::max);
        assert!(lo.abs() < 1e-6 && (hi - 10.0).abs() < 1e-6, "dimension line segment from 0 to 10, got {pieces:?}");
        assert!(
            pieces.iter().all(|(a, _)| (a.x - 8.0).abs() < 1e-6),
            "dimension line must be vertical at x=8, got {pieces:?}"
        );
    }

    // EXPLODE replaces the polyline with fresh Line/Arc entities; each piece
    // must carry the source thickness instead of resetting to 0 (#916).
    #[test]
    fn explode_keeps_lwpolyline_thickness() {
        use document::entities::LwVertex;
        use document::types::Vector2;

        let mut pl = LwPolyline::new();
        // One straight span + one bulged span, so the result holds a Line and
        // an Arc and both paths through the rebuild are covered.
        let mut v1 = LwVertex::new(Vector2::new(0.0, 0.0));
        v1.bulge = 1.0; // semicircle to the next vertex
        pl.vertices = vec![
            v1,
            LwVertex::new(Vector2::new(10.0, 0.0)),
            LwVertex::new(Vector2::new(20.0, 0.0)),
        ];
        pl.thickness = 4.0;

        let pieces = explode_polyline_segments(&EntityType::LwPolyline(pl));
        assert!(pieces.len() >= 2, "expected a line and an arc piece");
        for piece in &pieces {
            match piece {
                EntityType::Line(l) => assert!(
                    (l.thickness - 4.0).abs() < 1e-12,
                    "exploded line must keep thickness, got {}",
                    l.thickness
                ),
                EntityType::Arc(a) => assert!(
                    (a.thickness - 4.0).abs() < 1e-12,
                    "exploded arc must keep thickness, got {}",
                    a.thickness
                ),
                other => panic!("unexpected piece type: {other:?}"),
            }
        }
    }

    #[test]
    fn a_mesh_explodes_into_the_faces_it_draws() {
        use document::entities::{Face3D, Mesh, MeshFace, PolygonMeshEntity, PolygonMeshVertex};

        let doc = Document::new();
        let faces = |entity: EntityType| -> Vec<Face3D> {
            explode_entity(&entity, &doc)
                .into_iter()
                .map(|piece| match piece {
                    EntityType::Face3D(face) => *face,
                    other => panic!("unexpected piece type: {other:?}"),
                })
                .collect()
        };
        let at = |x: f64, y: f64| Vector3::new(x, y, 1.0);

        // A square beside an L of six corners.
        let mut mesh = Mesh::new();
        mesh.common.layer = "Roof".into();
        mesh.common.handle = Handle::new(0x99);
        mesh.vertices = vec![
            at(0.0, 0.0),
            at(4.0, 0.0),
            at(4.0, 4.0),
            at(0.0, 4.0),
            at(8.0, 0.0),
            at(8.0, 2.0),
            at(6.0, 2.0),
            at(6.0, 4.0),
        ];
        mesh.faces = vec![
            MeshFace::quad(0, 1, 2, 3),
            MeshFace::new(vec![1, 4, 5, 6, 7, 2]),
        ];
        let pieces = faces(EntityType::Mesh(Box::new(mesh.clone())));
        assert_eq!(pieces.len(), 5, "one quad and the four triangles of the L");
        assert!(pieces
            .iter()
            .all(|face| face.common.layer == "Roof" && face.common.handle.is_null()));
        assert_eq!(pieces[0].third_corner, at(4.0, 4.0));
        assert_eq!(pieces[0].invisible_edges.bits(), 0);
        // Three inner edges, each hidden on the two triangles beside it.
        let hidden: u32 = pieces[1..]
            .iter()
            .map(|face| face.invisible_edges.bits().count_ones())
            .sum();
        assert_eq!(hidden, 6);
        let area: f64 = pieces[1..]
            .iter()
            .map(|face| {
                let (a, b, c) = (face.first_corner, face.second_corner, face.third_corner);
                ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() / 2.0
            })
            .sum();
        assert!((area - 12.0).abs() < 1e-9, "{area}");

        // Smoothed once, every face splits into one quad per corner.
        mesh.subdivision_level = 1;
        assert_eq!(faces(EntityType::Mesh(Box::new(mesh))).len(), 10);

        let mut grid = PolygonMeshEntity::new();
        (grid.m_vertex_count, grid.n_vertex_count) = (3, 2);
        grid.vertices = (0..6)
            .map(|k| PolygonMeshVertex {
                location: at((k / 2) as f64, (k % 2) as f64),
                ..PolygonMeshVertex::new()
            })
            .collect();
        assert_eq!(faces(EntityType::PolygonMesh(grid)).len(), 2);
    }

    #[test]
    fn a_polyface_mesh_keeps_its_colours_and_hidden_edges_when_exploded() {
        use document::entities::{PolyfaceFace, PolyfaceMesh, PolyfaceVertex};
        use document::types::Color;

        let mut mesh = PolyfaceMesh::new();
        mesh.vertices = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]
            .map(|(x, y)| PolyfaceVertex::new(Vector3::new(x, y, 0.0)))
            .to_vec();
        let face = |indices: [i16; 4]| {
            let mut face = PolyfaceFace::triangle(0, 0, 0);
            [face.index1, face.index2, face.index3, face.index4] = indices;
            face
        };
        mesh.faces = vec![
            face([1, 2, -3, 0]),
            face([-1, 2, 3, 4]),
            face([1, 3, 0, 0]),
            face([4, 0, 0, 0]),
        ];
        mesh.faces[0].color = Some(Color::Index(3));
        let pieces = explode_entity(&EntityType::PolyfaceMesh(Box::new(mesh)), &Document::new());
        let [EntityType::Face3D(triangle), EntityType::Face3D(quad), EntityType::Line(line), EntityType::Point(point)] =
            pieces.as_slice()
        else {
            panic!("{pieces:?}");
        };
        assert_eq!(triangle.common.color, Color::Index(3));
        assert_eq!(quad.common.color, Color::ByLayer);
        // The edge from the third corner back to the first.
        assert!(triangle.invisible_edges.is_fourth_invisible());
        assert!(quad.invisible_edges.is_first_invisible());
        assert_eq!(quad.invisible_edges.bits().count_ones(), 1);
        assert_eq!(line.end, Vector3::new(4.0, 4.0, 0.0));
        assert_eq!(point.location, Vector3::new(0.0, 4.0, 0.0));
    }

    #[test]
    fn explode_keeps_polyline2d_extrusion() {
        use document::entities::Vertex2D;

        let mut pl = Polyline2D::new();
        pl.vertices = vec![
            Vertex2D::new(Vector3::new(0.0, 0.0, 0.0)),
            Vertex2D::new(Vector3::new(10.0, 0.0, 0.0)),
        ];
        pl.elevation = 2.0;
        pl.thickness = -4.0;
        pl.normal = Vector3::new(1.0, 0.0, 0.0);

        let pieces = explode_polyline_segments(&EntityType::Polyline2D(Box::new(pl)));
        let Some(EntityType::Line(line)) = pieces.first() else {
            panic!("expected one line");
        };
        assert_eq!(pieces.len(), 1);
        assert_eq!(line.normal, Vector3::new(1.0, 0.0, 0.0));
        assert!((line.thickness + 4.0).abs() < 1e-12);
        assert!((line.start.x - 2.0).abs() < 1e-12);
        assert!((line.end.x - 2.0).abs() < 1e-12);
    }

    /// The curve alone goes to pieces, not the frame that shapes it.
    #[test]
    fn exploding_a_spline_fit_polyline_leaves_its_frame_out() {
        use document::entities::{Polyline3D, Vertex2D, Vertex3DPolyline};

        let corners = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 5.0], [0.0, 10.0, 5.0]];
        for closed in [false, true] {
            let mut flat = Polyline2D::new();
            flat.vertices = corners
                .iter()
                .map(|c| Vertex2D::new(Vector3::new(c[0], c[1], 0.0)))
                .collect();
            flat.flags.set_closed(closed);
            assert!(crate::entities::polyline::spline_fit_polyline2d(&mut flat, 3, 8));

            let mut spatial = Polyline3D::new();
            spatial.vertices = corners
                .iter()
                .map(|c| Vertex3DPolyline::from_xyz(c[0], c[1], c[2]))
                .collect();
            spatial.flags.closed = closed;
            crate::entities::traits::PropertyEditable::apply_geom_prop(
                &mut spatial,
                "pl3_smooth",
                "Cubic",
            );
            assert!(spatial.flags.spline_fit);

            let samples = |count: usize| count - corners.len() - usize::from(!closed);
            let expected = [samples(flat.vertices.len()), samples(spatial.vertices.len())];
            let entities =
                [EntityType::Polyline2D(Box::new(flat)), EntityType::Polyline3D(Box::new(spatial))];
            for (entity, expected) in entities.iter().zip(expected) {
                // As TRIM takes it apart, and as EXPLODE does.
                for pieces in
                    [explode_polyline_segments(entity), explode_entity(entity, &Document::new())]
                {
                    assert_eq!(pieces.len(), expected, "closed {closed}: {}", pieces.len());
                    for piece in &pieces {
                        let EntityType::Line(line) = piece else {
                            panic!("expected lines");
                        };
                        let length = (line.end - line.start).length();
                        assert!(length > 1e-9 && length < 5.0, "closed {closed}: {length}");
                    }
                }
            }
        }
    }

    // RED (TDD): a real DIMLINEAR must survive save -> reload with its baked
    // *D geometry intact and a clean handle graph (no duplicates, no dangling
    // owners). Headless codec round-trip, no GUI needed.
    #[test]
    fn dimlinear_survives_save_reload_with_baked_geometry() {
        let mut failures = Vec::new();
        for ext in ["dxf", "dwg"] {
            let mut doc = Document::new();
            let mut d =
                DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
            d.definition_point = Vector3::new(0.0, 5.0, 0.0);
            d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
            doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
                .unwrap();

            let path =
                std::env::temp_dir().join(format!("ocs_dim_rt_{}.{ext}", std::process::id()));
            crate::io::save_as_version(&doc, &path, document::DxfVersion::AC1032).expect("save");
            let loaded = crate::io::load_file(&path).expect("load");
            let _ = std::fs::remove_file(&path);

            let mut seen = std::collections::HashSet::new();
            for e in loaded.entities() {
                if !seen.insert(e.common().handle) {
                    failures.push(format!("{ext}: duplicate handle {:?}", e.common().handle));
                }
            }
            let dims: Vec<_> = loaded
                .entities()
                .filter_map(|e| match e {
                    EntityType::Dimension(d) => Some(d.clone()),
                    _ => None,
                })
                .collect();
            if dims.len() != 1 {
                failures.push(format!("{ext}: dimension entity lost"));
                continue;
            }
            let block_name = dims[0].base().block_name.clone();
            if block_name.trim().is_empty() {
                failures.push(format!("{ext}: dimension came back blockless"));
                continue;
            }
            let Some(rec) = loaded.block_records.get(&block_name) else {
                failures.push(format!("{ext}: *D block {block_name} missing after reload"));
                continue;
            };
            let owned: Vec<Handle> = {
                let mut h = rec.entity_handles.clone();
                h.push(rec.block_entity_handle);
                h.push(rec.block_end_handle);
                h
            };
            if rec.entity_handles.is_empty() {
                failures.push(format!("{ext}: baked block has no sub-entities"));
            }
            for h in &owned {
                if h.is_null() || loaded.get_entity(*h).is_none() {
                    failures.push(format!(
                        "{ext}: dangling handle {h:?} in baked block {block_name}"
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "round-trip failures:\n{}",
            failures.join("\n")
        );
    }

    /// No extension dictionary may be referenced by more than one entity.
    /// Shared xdict ownership fails file validation as
    /// "Extension dictionary <H> Cannot access".
    fn assert_no_shared_xdicts(doc: &Document) {
        use std::collections::HashMap;
        let mut owners: HashMap<document::Handle, usize> = HashMap::new();
        for entity in doc.entities() {
            if let Some(xd) = entity.common().xdictionary_handle {
                if !xd.is_null() {
                    *owners.entry(xd).or_default() += 1;
                }
            }
        }
        let shared: Vec<_> = owners
            .iter()
            .filter(|(_, &n)| n > 1)
            .map(|(h, n)| format!("{h:?} x{n}"))
            .collect();
        assert!(
            shared.is_empty(),
            "shared extension dictionaries: {}",
            shared.join(", ")
        );
    }

    /// Baked dimension children must not share the dimension's extension
    /// dictionary. `dim_common` used to clone the dimension's full common
    /// block (including `xdictionary_handle`) onto every baked child, so an
    /// R2000 save of a drawing with N such children failed audit
    /// with exactly N "Cannot access" errors.
    #[test]
    fn baked_children_do_not_share_dimension_xdict() {
        let mut doc = Document::new();

        // Made-up dictionary object for the dimension to own.
        let dict_handle = doc.allocate_handle();
        let mut dict = document::objects::Dictionary::new();
        dict.handle = dict_handle;
        doc.objects
            .insert(dict_handle, document::objects::ObjectType::Dictionary(dict));

        // Blockless dimension carrying that dictionary, as a file-read
        // dimension with an extension dictionary would.
        let mut d = DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        d.definition_point = Vector3::new(0.0, 5.0, 0.0);
        d.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
        d.base.common.xdictionary_handle = Some(dict_handle);
        let dim_handle = doc
            .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(d))))
            .unwrap();

        bake_dimension_blocks(&mut doc);

        let block_name = match doc.get_entity(dim_handle) {
            Some(EntityType::Dimension(d)) => d.base().block_name.clone(),
            _ => panic!("dimension missing"),
        };
        let owned: Vec<Handle> = doc
            .block_records
            .get(&block_name)
            .unwrap()
            .entity_handles
            .clone();
        assert!(
            !owned.is_empty(),
            "baked block should own sub-entities for the invariant to mean anything"
        );
        // (a) no shared dictionary anywhere in the document.
        assert_no_shared_xdicts(&doc);
        // (b) the dimension keeps its dictionary.
        match doc.get_entity(dim_handle) {
            Some(EntityType::Dimension(d)) => assert_eq!(
                d.base().common.xdictionary_handle,
                Some(dict_handle),
                "the dimension must keep its own dictionary"
            ),
            _ => panic!("dimension missing"),
        }
        // (c) the baked children carry none.
        for h in &owned {
            match doc.get_entity(*h) {
                Some(e) => assert!(
                    e.common().xdictionary_handle.is_none(),
                    "baked child {h:?} must not carry an extension dictionary"
                ),
                None => panic!("baked child {h:?} missing"),
            }
        }
    }

    fn explode_test_leader(arrow_enabled: bool) -> document::entities::Leader {
        let mut leader = document::entities::Leader::new();
        leader.vertices = vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 5.0, 0.0)];
        leader.path_type = document::entities::LeaderPathType::StraightLine;
        leader.creation_type = document::entities::LeaderCreationType::NoAnnotation;
        leader.hookline_enabled = false;
        leader.arrow_enabled = arrow_enabled;
        leader.text_height = 1.0;
        leader
    }

    #[test]
    fn leader_explode_default_arrow_keeps_path_and_solid_at_first_vertex() {
        let leader = explode_test_leader(true);
        let pieces = explode_entity(&EntityType::Leader(Box::new(leader.clone())), &Document::new());
        assert_eq!(pieces.len(), 2, "one path and one filled arrowhead");
        let EntityType::Line(path) = &pieces[0] else {
            panic!("expected leader path")
        };
        assert_eq!(path.start, leader.vertices[0]);
        assert_eq!(path.end, leader.vertices[1]);
        let EntityType::Solid(arrow) = &pieces[1] else {
            panic!("expected filled arrow")
        };
        assert_eq!(arrow.first_corner, leader.vertices[0]);
        for corner in [arrow.second_corner, arrow.third_corner] {
            let (dx, dy) = (corner.x - path.start.x, corner.y - path.start.y);
            assert!(dx * 10.0 + dy * 5.0 > 0.0, "arrow body must face the path");
        }
        assert_ne!(arrow.second_corner, arrow.third_corner);
    }

    #[test]
    fn leader_explode_arrow_off_keeps_only_path_and_attributes() {
        let mut leader = explode_test_leader(false);
        leader.common.layer = "LEADERS".into();
        leader.common.color = document::types::Color::from_index(3);
        leader.common.linetype = "DASHED".into();
        leader.common.line_weight = document::types::LineWeight::from_value(35);
        let pieces = explode_entity(&EntityType::Leader(Box::new(leader.clone())), &Document::new());
        assert_eq!(pieces.len(), 1);
        let EntityType::Line(path) = &pieces[0] else {
            panic!("expected leader path")
        };
        assert_eq!(path.start, leader.vertices[0]);
        assert_eq!(path.end, leader.vertices[1]);
        assert_eq!(path.common.handle, Handle::NULL);
        assert_eq!(path.common.layer, leader.common.layer);
        assert_eq!(path.common.color, leader.common.color);
        assert_eq!(path.common.linetype, leader.common.linetype);
        assert_eq!(path.common.line_weight, leader.common.line_weight);
    }

    #[test]
    fn leader_explode_hookline_and_dimstyle_overrides_match_render() {
        use crate::entities::dim_override as dov;
        use document::xdata::XDataValue;
        let mut leader = explode_test_leader(false);
        leader.hookline_enabled = true;
        for (code, value) in [
            (dov::DIMASZ, XDataValue::Real(2.0)),
            (dov::DIMSCALE, XDataValue::Real(1.0)),
            (dov::DIMCLRD, XDataValue::Integer16(1)),
            (dov::DIMLWD, XDataValue::Integer16(50)),
        ] {
            dov::set_on_common(&mut leader.common, code, Some(value));
        }
        let pieces = explode_entity(&EntityType::Leader(Box::new(leader)), &Document::new());
        assert_eq!(pieces.len(), 2);
        let EntityType::Line(hook) = &pieces[1] else {
            panic!("expected hookline")
        };
        assert_eq!(hook.start, Vector3::new(10.0, 5.0, 0.0));
        assert_eq!(hook.end, Vector3::new(12.0, 5.0, 0.0));
        for piece in pieces {
            assert_eq!(piece.common().color, document::types::Color::from_index(1));
            assert_eq!(
                piece.common().line_weight,
                document::types::LineWeight::from_value(50)
            );
        }
    }

    #[test]
    fn multileader_explode_leader_type_none_keeps_only_content() {
        // A leader of type None draws only its content, so that is all it
        // explodes into: no arrowhead and no landing.
        let mut ml = explode_test_multileader();
        ml.path_type = document::entities::MultiLeaderPathType::Invisible;
        let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml)), &Document::new());
        assert_eq!(pieces.len(), 1, "{pieces:?}");
        assert!(matches!(pieces[0], EntityType::MText(_)));
    }

    #[test]
    fn multileader_explode_mtext_keeps_path_landing_arrow_and_content() {
        use document::entities::mtext::AttachmentPoint;
        let ml = explode_test_multileader();
        let pieces = explode_entity(
            &EntityType::MultiLeader(Box::new(ml.clone())),
            &Document::new(),
        );
        assert_eq!(pieces.len(), 4, "path, landing, filled arrow and MTEXT");
        let lines: Vec<_> = pieces
            .iter()
            .filter_map(|e| match e {
                EntityType::Line(line) => Some((line.start, line.end)),
                _ => None,
            })
            .collect();
        assert_eq!(
            lines,
            vec![
                (Vector3::ZERO, Vector3::new(10.0, 5.0, 0.0)),
                (Vector3::new(10.0, 5.0, 0.0), Vector3::new(12.0, 5.0, 0.0)),
            ]
        );
        let arrow = pieces
            .iter()
            .find_map(|e| match e {
                EntityType::Solid(solid) => Some(solid),
                _ => None,
            })
            .expect("closed filled arrow must become a SOLID");
        assert_eq!(arrow.first_corner, Vector3::ZERO);
        assert_ne!(arrow.second_corner, arrow.third_corner);
        for corner in [arrow.second_corner, arrow.third_corner] {
            assert!(corner.x * 10.0 + corner.y * 5.0 > 0.0);
        }
        let text = pieces
            .iter()
            .find_map(|e| match e {
                EntityType::MText(text) => Some(text),
                _ => None,
            })
            .expect("content must remain MTEXT");
        assert_eq!(text.value, ml.context.text_string);
        assert_eq!(text.insertion_point, ml.context.text_location);
        assert_eq!(text.height, ml.context.text_height);
        assert_eq!(text.rectangle_width, ml.context.text_width);
        assert_eq!(text.attachment_point, AttachmentPoint::TopLeft);
        for piece in &pieces {
            assert_eq!(piece.common().layer, ml.common.layer);
            assert_eq!(piece.common().color, ml.common.color);
            assert_eq!(piece.common().line_weight, ml.common.line_weight);
            assert_eq!(piece.common().handle, Handle::NULL);
        }
    }

    fn explode_test_multileader() -> document::entities::MultiLeader {
        use document::entities::multileader::TextAttachmentPointType;
        let mut ml = document::entities::MultiLeader::with_text(
            "note",
            Vector3::new(13.0, 6.0, 0.0),
            vec![Vector3::ZERO],
        );
        ml.common.layer = "MLEADERS".into();
        ml.common.color = document::types::Color::from_index(3);
        ml.common.line_weight = document::types::LineWeight::from_value(35);
        ml.context.text_height = 2.0;
        ml.context.text_width = 20.0;
        ml.context.text_attachment_point = TextAttachmentPointType::TopLeft;
        ml.context.arrowhead_size = 2.0;
        let root = &mut ml.context.leader_roots[0];
        root.connection_point = Vector3::new(10.0, 5.0, 0.0);
        root.direction = Vector3::new(1.0, 0.0, 0.0);
        root.landing_distance = 2.0;
        // A context with a plane of its own keeps its text where it is stored.
        ml.context.base_point = Vector3::new(10.0, 5.0, 0.0);
        ml
    }

    /// The line under the text comes along in the leader's colour, and a
    /// leader whose landing is off ends where it is drawn to, at the end of it.
    #[test]
    fn multileader_explode_keeps_the_line_under_its_text() {
        let mut ml = explode_test_multileader();
        ml.context.arrowhead_size = 0.0;
        ml.context.text_left_attachment = document::entities::TextAttachmentType::BottomLine;
        ml.line_color = document::types::Color::from_index(1);
        ml.enable_dogleg = false;
        let lines = |ml: &document::entities::MultiLeader| -> Vec<_> {
            let label = EntityType::MultiLeader(Box::new(ml.clone()));
            explode_entity(&label, &Document::new())
                .into_iter()
                .filter_map(|piece| match piece {
                    EntityType::Line(line) => Some(line),
                    _ => None,
                })
                .collect()
        };
        let end = Vector3::new(12.0, 5.0, 0.0);
        let [leader, under] = &lines(&ml)[..] else {
            panic!("a leader and a line under its text");
        };
        assert_eq!((leader.start, leader.end), (Vector3::ZERO, end));
        assert_eq!((under.start, under.end.y, under.common.color), (end, 5.0, ml.line_color));
        assert!(under.end.x > ml.context.text_location.x, "it goes on to the text's far side");
        ml.text_frame = true;
        assert_eq!(lines(&ml).len(), 1, "a framed text has no line under it");
    }

    /// A label comes out of a block that has a base point of its own without the
    /// plane it did not have, and out of a mirrored one it is still read, by its
    /// landing.
    #[test]
    fn a_label_out_of_a_block_goes_by_its_landing() {
        use crate::entities::multileader_text::{reading_angle, settle, stands_by_its_landing};
        let mut document = Document::new();
        let mut ml = explode_test_multileader();
        ml.context.text_direction = Vector3::new(1.0, 0.0, 0.0);
        settle(&mut ml, &document);
        let mut block = document::tables::BlockRecord::new("NOTES");
        block.handle = document.allocate_handle();
        block.base_point = Vector3::new(100.0, 50.0, 0.0);
        let owner = block.handle;
        document.block_records.add(block).unwrap();
        let mut bare = ml.clone();
        bare.context.base_point = Vector3::ZERO;
        for mut label in [ml, bare] {
            label.common.owner_handle = owner;
            document.add_entity(EntityType::MultiLeader(Box::new(label))).unwrap();
        }
        for (x, y, column) in [(1.0, 1.0, 0), (-1.0, 1.0, 2), (1.0, -1.0, 0), (-2.0, -2.0, 0)] {
            let mut insert = document::entities::Insert::new("NOTES", Vector3::ZERO);
            insert.set_x_scale(x);
            insert.set_y_scale(y);
            let labels: Vec<_> = explode_entity(&EntityType::Insert(Box::new(insert)), &document)
                .into_iter()
                .filter_map(|piece| match piece {
                    EntityType::MultiLeader(label) => Some(label),
                    _ => None,
                })
                .collect();
            assert_eq!(labels.len(), 2);
            assert_ne!(labels[0].context.base_point, Vector3::ZERO);
            assert_eq!(labels[1].context.base_point, Vector3::ZERO, "it goes by its landing");
            for label in &labels {
                let point = label.context.text_attachment_point;
                assert_eq!(crate::entities::multileader::attachment_column(point), column);
                assert!(stands_by_its_landing(label, &document), "{x} by {y}");
                // Turned over both ways it is turned round, not mirrored.
                let upright = reading_angle(label).cos() > 0.0;
                assert_eq!(upright, x * y < 0.0 || x > 0.0, "{x} by {y}");
            }
        }
    }

    #[test]
    fn multileader_explode_arrow_off_keeps_lines_and_mtext_attributes() {
        let doc = Document::new();
        let mut ml = explode_test_multileader();
        ml.context.arrowhead_size = 0.0;
        ml.line_color = document::types::Color::from_rgb(12, 34, 56);
        ml.line_weight = document::types::LineWeight::from_value(50);
        ml.common.linetype = "DASHED".into();
        let style = doc.text_styles.iter().next().expect("default text style");
        ml.context.text_style_handle = Some(style.handle);
        let style_name = style.name.clone();
        ml.context.text_direction = Vector3::new(0.0, 1.0, 0.0);
        let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml.clone())), &doc);
        assert_eq!(pieces.len(), 3, "two LINEs and MTEXT even without an arrow");
        assert!(!pieces.iter().any(|e| matches!(e, EntityType::Solid(_))));
        assert_eq!(
            pieces
                .iter()
                .filter(|e| matches!(e, EntityType::Line(_)))
                .count(),
            2
        );
        for piece in &pieces {
            match piece {
                EntityType::Line(line) => {
                    assert_eq!(line.common.color, ml.line_color);
                    assert_eq!(line.common.line_weight, ml.line_weight);
                    assert_eq!(line.common.linetype, "Continuous");
                }
                EntityType::MText(text) => {
                    assert_eq!(text.value, "note");
                    assert_eq!(text.insertion_point, ml.context.text_location);
                    assert_eq!(text.rotation, std::f64::consts::FRAC_PI_2);
                    assert_eq!(
                        text.attachment_point,
                        document::entities::mtext::AttachmentPoint::TopLeft
                    );
                    assert_eq!(text.style, style_name);
                    assert_eq!(text.common.color, ml.common.color);
                }
                _ => panic!("unexpected replacement"),
            }
        }
    }

    #[test]
    fn multileader_explode_followup_multiple_roots_and_lines() {
        let mut ml = explode_test_multileader();
        ml.context.arrowhead_size = 6.0;
        let mut root = ml.context.leader_roots[0].clone();
        root.connection_point = Vector3::new(10.0, 0.0, 0.0);
        root.lines[0].points = vec![Vector3::ZERO];
        let mut extra = root.lines[0].clone();
        extra.points = vec![Vector3::new(0.0, -10.0, 0.0)];
        root.lines.push(extra);
        let mut other = root.clone();
        // This path coincides with the first arrow's upper edge; it is still a LINE.
        other.connection_point = Vector3::new(6.0, 1.0, 0.0);
        other.lines[1].points = vec![Vector3::new(0.0, 10.0, 0.0)];
        ml.context.leader_roots = vec![root, other];
        let pieces = explode_entity(
            &EntityType::MultiLeader(Box::new(ml.clone())),
            &Document::new(),
        );
        let lines: Vec<_> = pieces
            .iter()
            .filter_map(|e| match e {
                EntityType::Line(l) => Some((l.start, l.end)),
                _ => None,
            })
            .collect();
        for root in &ml.context.leader_roots {
            for line in &root.lines {
                assert!(
                    lines.contains(&(line.points[0], root.connection_point)),
                    "missing leader path"
                );
            }
            assert!(
                lines.contains(&(
                    root.connection_point,
                    root.connection_point + Vector3::new(2.0, 0.0, 0.0)
                )),
                "missing landing"
            );
        }
        assert_eq!(lines.len(), 6);
        assert_eq!(
            pieces
                .iter()
                .filter(|e| matches!(e, EntityType::Solid(_)))
                .count(),
            4
        );
        assert_eq!(
            pieces
                .iter()
                .filter(|e| matches!(e, EntityType::MText(_)))
                .count(),
            1
        );
    }

    #[test]
    fn multileader_explode_followup_block_attributes() {
        use document::entities::{multileader::BlockAttribute, AttributeDefinition};
        let mut doc = Document::new();
        let mut style = doc.text_styles.iter().next().unwrap().clone();
        style.name = "LABEL_STYLE".into();
        style.handle = doc.allocate_handle();
        doc.text_styles.add(style).unwrap();
        let mut record = BlockRecord::new("LABEL");
        record.handle = doc.allocate_handle();
        record.base_point = Vector3::new(1.0, 2.0, 0.0);
        for tag in ["ID", "TYPE"] {
            let mut definition = AttributeDefinition::simple(tag);
            definition.insertion_point = Vector3::new(2.0, 2.0, 0.0);
            definition.height = 3.0;
            definition.text_style = "LABEL_STYLE".into();
            let handle = doc
                .add_entity(EntityType::AttributeDefinition(Box::new(definition)))
                .unwrap();
            record.entity_handles.push(handle);
        }
        let mut ml = explode_test_multileader();
        ml.content_type = document::entities::LeaderContentType::Block;
        ml.context.has_block_contents = true;
        ml.block_content_handle = Some(record.handle);
        ml.context.block_content_location = Vector3::new(20.0, 10.0, 0.0);
        ml.block_connection_type = document::entities::BlockContentConnectionType::BasePoint;
        ml.block_scale = Vector3::new(2.0, 2.0, 2.0);
        ml.context.block_content_scale = ml.block_scale;
        ml.context.block_rotation = std::f64::consts::FRAC_PI_2;
        let mut value = BlockAttribute::new("stored ID");
        value.attribute_definition_handle = Some(record.entity_handles[0]);
        let mut indexed = BlockAttribute::new("stored TYPE");
        indexed.index = 1;
        ml.block_attributes = vec![indexed, value];
        doc.block_records.add(record).unwrap();
        let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml)), &doc);
        let insert = pieces
            .iter()
            .find_map(|e| match e {
                EntityType::Insert(i) => Some(i),
                _ => None,
            })
            .expect("block content must become an INSERT");
        assert_eq!(insert.block_name, "LABEL");
        assert_eq!(insert.insert_point, Vector3::new(20.0, 10.0, 0.0));
        assert_eq!(insert.x_scale(), 2.0);
        assert_eq!(insert.rotation, std::f64::consts::FRAC_PI_2);
        assert_eq!(insert.attributes.len(), 2);
        for (attribute, tag, value) in [
            (&insert.attributes[0], "ID", "stored ID"),
            (&insert.attributes[1], "TYPE", "stored TYPE"),
        ] {
            assert_eq!(attribute.tag, tag);
            assert_eq!(attribute.value, value);
            assert_eq!(attribute.text_style, "LABEL_STYLE");
            assert!((attribute.height - 6.0).abs() < 1e-9);
            assert!((attribute.rotation - insert.rotation).abs() < 1e-9);
            assert!((attribute.insertion_point - Vector3::new(20.0, 12.0, 0.0)).length() < 1e-9);
        }
    }

    #[test]
    fn multileader_explode_followup_text_frame() {
        let mut ml = explode_test_multileader();
        ml.text_frame = true;
        ml.context.landing_gap = 1.0;
        let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml)), &Document::new());
        let text = pieces
            .iter()
            .find_map(|e| match e {
                EntityType::MText(t) => Some(t),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            text.background_fill_flags, 0,
            "the frame stays out of the MTEXT"
        );
        let frame = pieces
            .iter()
            .find_map(|e| match e {
                EntityType::LwPolyline(p) => Some(p),
                _ => None,
            })
            .expect("the frame becomes its own polyline");
        assert_eq!(frame.vertices.len(), 5);
        assert_eq!(frame.vertices[0].location, frame.vertices[4].location);
        let (p0, p2) = (frame.vertices[0].location, frame.vertices[2].location);
        let above = p0.y - text.insertion_point.y;
        assert!(
            (0.9..=1.0 + 1e-9).contains(&above),
            "frame top is the landing gap above the text: {above}"
        );
        assert!(p0.x < text.insertion_point.x && p2.x > text.insertion_point.x && p2.y < p0.y);
    }

    #[test]
    fn multileader_displayed_frame_matches_exploded_frame() {
        use crate::scene::convert::multileader_tess::MultiLeaderTess;
        let doc = Document::new();
        let mut ml = explode_test_multileader();
        ml.text_frame = true;
        ml.context.landing_gap = 1.0;
        // The mask border offset must not move the frame.
        ml.context.background_mask_fill_on = true;
        ml.context.background_scale_factor = 1.5;
        let wires = ml.tessellate(
            &doc,
            Handle::NULL,
            false,
            [1.0; 4],
            1.0,
            1.0,
            None,
            None,
            None,
            None,
            None,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            Default::default(),
        );
        let bounds = |pts: &mut dyn Iterator<Item = [f64; 2]>| {
            pts.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, [x, y]| {
                [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
            })
        };
        let shown = wires
            .iter()
            .filter(|w| {
                let p = &w.geom.points;
                p.len() == 5 && p[0] == p[4]
            })
            .map(|w| bounds(&mut w.geom.points.iter().map(|p| [p[0] as f64, p[1] as f64])))
            .collect::<Vec<_>>();
        assert_eq!(shown.len(), 1, "one closed frame among the display wires");
        let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml)), &doc);
        let frame = pieces
            .iter()
            .find_map(|e| match e {
                EntityType::LwPolyline(p) => Some(p),
                _ => None,
            })
            .expect("the frame explodes into a polyline");
        let exploded = bounds(&mut frame.vertices.iter().map(|v| [v.location.x, v.location.y]));
        for (a, b) in shown[0].iter().zip(exploded) {
            assert!(
                (a - b).abs() < 1e-3,
                "displayed frame {:?} stands where EXPLODE leaves it {exploded:?}",
                shown[0]
            );
        }
    }

    #[test]
    fn multileader_explode_followup_annotation_scale() {
        for annotative in [false, true] {
            let mut ml = explode_test_multileader();
            ml.enable_annotation_scale = annotative;
            ml.scale_factor = 30.0;
            ml.context.scale_factor = 4.0;
            ml.extend_leader_to_text = true;
            ml.context.landing_gap = 1.0;
            ml.context.text_location.x = 20.0;
            ml.context.text_height = 0.0;
            ml.text_height = 2.0;
            let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml)), &Document::new());
            let text = pieces
                .iter()
                .find_map(|e| match e {
                    EntityType::MText(t) => Some(t),
                    _ => None,
                })
                .unwrap();
            assert_eq!(text.height, if annotative { 8.0 } else { 60.0 });
            assert_eq!(text.insertion_point, Vector3::new(20.0, 6.0, 0.0));
            assert_eq!(text.rectangle_width, 20.0);
            let arrow = pieces
                .iter()
                .find_map(|e| match e {
                    EntityType::Solid(s) => Some(s),
                    _ => None,
                })
                .unwrap();
            let base = (arrow.second_corner + arrow.third_corner) * 0.5;
            assert!(
                (base.length() - 2.0).abs() < 1e-5,
                "resolved arrow size must not change"
            );
            assert!(
                pieces.iter().any(|e| matches!(e, EntityType::Line(l)
                if l.start == Vector3::new(12.0, 5.0, 0.0)
                && l.end == Vector3::new(19.0, 5.0, 0.0))),
                "landing gap must stay resolved"
            );
        }
    }

    #[test]
    fn multileader_explode_replacements_erase_only_replaced_source() {
        let mut scene = crate::scene::Scene::new();
        let ml = scene.add_entity(EntityType::MultiLeader(
            Box::new(explode_test_multileader()),
        ));
        let untouched = scene.add_entity(EntityType::MText(Box::new(
            document::entities::MText::with_value("unselected", Vector3::new(100.0, 100.0, 0.0)),
        )));
        let unsupported = scene.add_entity(EntityType::Line(LineEnt::new()));
        let handles = [ml, unsupported];
        let selected: Vec<_> = handles
            .iter()
            .map(|h| (*h, scene.session.document.get_entity(*h).unwrap()))
            .collect();
        let replacements = plan_explode(&selected, &scene.session.document);
        assert_eq!(replacements.len(), 1);
        assert_eq!(replacements[0].0, ml);
        assert_eq!(apply_explode_replacements(&mut scene, replacements), 1);
        assert!(scene.session.document.get_entity(ml).is_none());
        assert!(scene.session.document.get_entity(untouched).is_some());
        assert!(scene.session.document.get_entity(unsupported).is_some());
        assert_eq!(
            scene
                .session.document
                .entities()
                .filter(|e| matches!(e, EntityType::MText(text) if text.value == "note"))
                .count(),
            1
        );
    }

    #[test]
    fn leader_explode_replacements_preserve_unexploded_linked_entities() {
        for (explode_leader, explode_annotation) in [(true, true), (true, false), (false, true)] {
            let mut scene = crate::scene::Scene::new();
            let mut mtext = document::entities::MText::new();
            mtext.value = "note".into();
            let annotation = scene.add_entity(EntityType::MText(Box::new(mtext)));
            let mut leader = explode_test_leader(true);
            leader.annotation_handle = annotation;
            let leader_handle = scene.add_entity(EntityType::Leader(Box::new(leader)));
            // This linked leader is also selected but cannot produce any pieces.
            let mut empty = document::entities::Leader::new();
            empty.vertices.clear();
            empty.annotation_handle = annotation;
            let empty_handle = scene.add_entity(EntityType::Leader(Box::new(empty)));
            let mut handles = vec![empty_handle];
            if explode_leader {
                handles.push(leader_handle);
            }
            if explode_annotation {
                handles.push(annotation);
            }
            let selected: Vec<_> = handles
                .iter()
                .map(|&h| (h, scene.session.document.get_entity(h).unwrap()))
                .collect();
            let replacements = plan_explode(&selected, &scene.session.document);
            assert_eq!(
                replacements.len(),
                explode_leader as usize + explode_annotation as usize
            );
            apply_explode_replacements(&mut scene, replacements);
            assert_eq!(
                scene.session.document.get_entity(leader_handle).is_none(),
                explode_leader
            );
            assert_eq!(
                scene.session.document.get_entity(annotation).is_none(),
                explode_annotation
            );
            assert!(scene.session.document.get_entity(empty_handle).is_some());
            let entities: Vec<_> = scene.session.document.entities().collect();
            assert_eq!(
                entities
                    .iter()
                    .filter(|e| matches!(e, EntityType::Line(_)))
                    .count(),
                explode_leader as usize
            );
            assert_eq!(
                entities
                    .iter()
                    .filter(|e| matches!(e, EntityType::Solid(_)))
                    .count(),
                explode_leader as usize
            );
            let notes: Vec<_> = entities
                .iter()
                .filter_map(|e| match e {
                    EntityType::Text(text) => Some(text.value.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(
                notes,
                if explode_annotation {
                    vec!["note"]
                } else {
                    vec![]
                }
            );
        }
    }
}

