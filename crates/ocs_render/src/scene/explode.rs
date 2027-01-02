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

mod dimension;
use dimension::{dim_common, dim_seg, with_dim_linetype};
pub use dimension::{bake_dimension_blocks, explode_dimension, invalidate_dim_block};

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
            let blocks = crate::entities::arch::shown_blocks(entity, document);
            if blocks.is_empty() {
                return explode_proxy(entity, document);
            }
            blocks
                .into_iter()
                .flat_map(|insert| {
                    explode_entity_in_context(&EntityType::Insert(Box::new(insert)), document, annotation_scale_handle)
                })
                .collect()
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
        let closed = matches!(points.as_slice(), [first, _, .., last] if first.distance(last) <= 1e-12);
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
        for tri in fill.tris.as_chunks::<3>().0 {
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
    use crate::entities::multileader::block_content_insert;
    use crate::entities::multileader_plane::{coordinates_of, vector};
    use crate::entities::multileader_text::LeaderText;
    use crate::scene::convert::multileader_tess::MultiLeaderTess;
    use document::entities::LeaderContentType;
    let common_for = |color| leader_piece_common(ml, color);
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
                crate::scene::convert::tessellate::WireDraw {
                    anno_scale,
                    // Exploded pieces carry no colour, so no fading applies.
                    ..crate::scene::convert::tessellate::WireDraw::new([1.0; 4], [0.0; 4])
                },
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
    if let (Some(path), Some(model)) = (models.first(), arrows) {
        let arrows = arrows_only(path, model);
        pieces.extend(explode_leader_wire(&arrows, common.clone(), plane));
    }
    if let Some(shown) = LeaderText::shown(ml, doc, f64::from(anno_scale)) {
        let placed = shown.placed();
        let [x, y, elevation] = placed.insertion;
        let in_the_drawing = |point| {
            let at = placed.in_the_drawing(point);
            Vector3::new(at.x, at.y, at.z)
        };
        let text = leader_text(ml, doc, &shown, in_the_drawing([x, y]), placed.rotation);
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

/// The common part of a piece of `ml` that has `color`; ByLayer and ByBlock
/// inherit the host's colour, as color_or_inherit does.
fn leader_piece_common(
    ml: &document::entities::MultiLeader,
    color: document::types::Color,
) -> EntityCommon {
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
}

/// `model`, a leader drawn with its arrowheads, less the runs of `path`, the
/// same leader without them.
fn arrows_only(
    path: &crate::display::wire_model::WireModel,
    mut model: crate::display::wire_model::WireModel,
) -> crate::display::wire_model::WireModel {
    type Run = Vec<([f32; 3], [f32; 3])>;
    let runs = |points: &[[f32; 3]], low: &crate::display::point_residuals::PointResiduals| -> Vec<Run> {
        let (mut out, mut run) = (Vec::new(), Vec::new());
        for (i, p) in points.iter().enumerate() {
            if p[0].is_nan() {
                out.push(std::mem::take(&mut run));
            } else {
                let l = low.get(i).unwrap_or([0.0; 3]);
                run.push((*p, l));
            }
        }
        out.push(run);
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
    model
}

/// The text of `ml`, shown as `shown`, as an MTEXT at `insertion`.
fn leader_text(
    ml: &document::entities::MultiLeader,
    doc: &Document,
    shown: &crate::entities::multileader_text::LeaderText<'_>,
    insertion: Vector3,
    rotation: f64,
) -> document::entities::MText {
    use document::entities::mtext::{AttachmentPoint, DrawingDirection};
    let ctx = &ml.context;
    let mut text = document::entities::MText::with_value(&ctx.text_string, insertion);
    text.common = leader_piece_common(ml, ctx.text_color);
    text.height = shown.height;
    text.rectangle_width = ctx.text_width * shown.scale;
    text.rotation = rotation;
    if !crate::entities::multileader_plane::coordinates_of(ml).is_identity() {
        let [reading, _] = crate::entities::multileader::reading_axes(ml);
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
    text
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
                && fill.as_chunks::<3>().0.iter().any(|tri| {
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
    for tri in fill.as_chunks::<3>().0 {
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
        // Three points that stand for a circle or an arc, not for two lines.
        use document::entities::WireType;
        if matches!(wire.wire_type, WireType::Circle | WireType::Arc) && wire.points.len() == 3 {
            let mut one = document::entities::Region::new();
            one.common = common.clone();
            one.wires = vec![wire.clone()];
            out.extend(EntityType::Region(Box::new(one)).explode());
            continue;
        }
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
        Curve::Nurbs(nurbs) => nurbs_as_circular_piece(nurbs),
        _ => None,
    }
}

/// The arc `nurbs` runs along, when every point of it lies on one circle.
fn nurbs_as_circular_piece(nurbs: &ocs_geom::geom2d::NurbsCurve) -> Option<CircularPiece> {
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

fn append_region_loops(
    plane: &ocs_geom::space::Plane,
    loops: &[Vec<ocs_geom::geom2d::Curve>],
    common: &EntityCommon,
    out: &mut Vec<EntityType>,
) {
    let Some(region) = RegionPlane::of(plane, common) else {
        return;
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
                out.push(region.circle(first.centre, first.radius));
                continue;
            }
        }

        // Collapse a closed loop of coaxial equal-axes elliptical arcs into one full Ellipse.
        if let Some(ellipse) = whole_ellipse(ring) {
            if let Some(ent) = region.ellipse(ellipse, 0.0, std::f64::consts::TAU) {
                out.push(ent);
                continue;
            }
        }

        out.extend(ring.iter().filter_map(|piece| region.piece(piece)));
    }
}

/// The plane of a region, and what the pieces of its outline share.
struct RegionPlane<'a> {
    plane: &'a ocs_geom::space::Plane,
    common: &'a EntityCommon,
    normal: Vector3,
    normal_tuple: (f64, f64, f64),
    ocs_x: DVec3,
    ocs_y: DVec3,
}

impl<'a> RegionPlane<'a> {
    fn of(plane: &'a ocs_geom::space::Plane, common: &'a EntityCommon) -> Option<Self> {
        let normal_arr = plane.normal()?;
        let normal = Vector3::new(normal_arr[0], normal_arr[1], normal_arr[2]);
        let normal_tuple = (normal.x, normal.y, normal.z);
        let (ax, ay) = crate::entities::transform::ocs_axes(normal_tuple);
        let ocs_x = DVec3::new(ax.0, ax.1, ax.2);
        let ocs_y = DVec3::new(ay.0, ay.1, ay.2);
        Some(Self { plane, common, normal, normal_tuple, ocs_x, ocs_y })
    }

    fn circle(&self, centre: [f64; 2], radius: f64) -> EntityType {
        let wcs_c = self.plane.point_at(centre);
        let (ox, oy, oz) = crate::entities::transform::wcs_point_to_ocs(
            (wcs_c[0], wcs_c[1], wcs_c[2]),
            self.normal_tuple,
        );
        let mut circle = CircleEnt::new();
        circle.common = self.common.clone();
        circle.center = Vector3::new(ox, oy, oz);
        circle.radius = radius;
        circle.normal = self.normal;
        EntityType::Circle(circle)
    }

    fn ellipse(
        &self,
        ellipse: &ocs_geom::geom2d::Ellipse,
        start_param: f64,
        end_param: f64,
    ) -> Option<EntityType> {
        if ellipse.major_radius <= 1e-12 || ellipse.minor_radius <= 1e-12 {
            return None;
        }
        let wcs_c = self.plane.point_at(ellipse.centre);
        let tip = self.plane.point_at([
            ellipse.centre[0] + ellipse.major_axis[0] * ellipse.major_radius,
            ellipse.centre[1] + ellipse.major_axis[1] * ellipse.major_radius,
        ]);
        let mut ent = document::entities::Ellipse::new();
        ent.common = self.common.clone();
        ent.center = Vector3::new(wcs_c[0], wcs_c[1], wcs_c[2]);
        ent.major_axis = Vector3::new(tip[0] - wcs_c[0], tip[1] - wcs_c[1], tip[2] - wcs_c[2]);
        ent.minor_axis_ratio = ellipse.minor_radius / ellipse.major_radius;
        ent.start_parameter = start_param;
        ent.end_parameter = end_param;
        ent.normal = self.normal;
        Some(EntityType::Ellipse(Box::new(ent)))
    }

    fn arc(&self, piece: &CircularPiece) -> EntityType {
        let wcs_c = DVec3::from_array(self.plane.point_at(piece.centre));
        let (ox, oy, oz) = crate::entities::transform::wcs_point_to_ocs(
            (wcs_c.x, wcs_c.y, wcs_c.z),
            self.normal_tuple,
        );
        let wcs_start = DVec3::from_array(self.plane.point_at(piece.start_pt));
        let wcs_mid = DVec3::from_array(self.plane.point_at(piece.mid_pt));
        let wcs_end = DVec3::from_array(self.plane.point_at(piece.end_pt));

        let start_dir = wcs_start - wcs_c;
        let mid_dir = wcs_mid - wcs_c;
        let end_dir = wcs_end - wcs_c;

        let ang_start = norm_angle(start_dir.dot(self.ocs_y).atan2(start_dir.dot(self.ocs_x)));
        let ang_mid = norm_angle(mid_dir.dot(self.ocs_y).atan2(mid_dir.dot(self.ocs_x)));
        let ang_end = norm_angle(end_dir.dot(self.ocs_y).atan2(end_dir.dot(self.ocs_x)));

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
        arc.common = self.common.clone();
        arc.center = Vector3::new(ox, oy, oz);
        arc.radius = piece.radius;
        arc.start_angle = start_angle;
        arc.end_angle = end_angle;
        arc.normal = self.normal;
        EntityType::Arc(arc)
    }

    /// The object for one piece of an outline; None for one without length.
    fn piece(&self, piece: &ocs_geom::geom2d::Curve) -> Option<EntityType> {
        use ocs_geom::geom2d::Curve;
        if let Some(circ) = as_circular_piece(piece) {
            return Some(if (circ.sweep - std::f64::consts::TAU).abs() <= 1e-6 {
                self.circle(circ.centre, circ.radius)
            } else {
                self.arc(&circ)
            });
        }
        match piece {
            Curve::Line(line) => {
                let start = self.plane.point_at(line.start);
                let end = self.plane.point_at(line.end);
                let s = Vector3::new(start[0], start[1], start[2]);
                let e = Vector3::new(end[0], end[1], end[2]);
                if (e - s).length() <= 1e-12 {
                    return None;
                }
                Some(EntityType::Line(LineEnt {
                    common: self.common.clone(),
                    start: s,
                    end: e,
                    normal: self.normal,
                    ..LineEnt::new()
                }))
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
                self.ellipse(&arc.ellipse, start_param, end_param)
            }
            Curve::Nurbs(nurbs) => {
                let mut spline = document::entities::Spline::new();
                spline.common = self.common.clone();
                spline.degree = nurbs.degree() as i32;
                spline.knots = nurbs.knots().to_vec();
                spline.control_points = nurbs
                    .control_points()
                    .iter()
                    .map(|&uv| {
                        let p = self.plane.point_at(uv);
                        Vector3::new(p[0], p[1], p[2])
                    })
                    .collect();
                if nurbs.is_rational() {
                    spline.weights = nurbs.weights().to_vec();
                    spline.flags.rational = true;
                }
                spline.flags.planar = true;
                spline.flags.closed = nurbs.is_closed();
                spline.normal = self.normal;
                Some(EntityType::Spline(Box::new(spline)))
            }
            _ => None,
        }
    }
}

/// The ellipse the arcs of `ring` go round once, when they are all of one.
fn whole_ellipse(ring: &[ocs_geom::geom2d::Curve]) -> Option<&ocs_geom::geom2d::Ellipse> {
    use ocs_geom::geom2d::Curve;
    let [Curve::Ellipse(first), rest @ ..] = ring else {
        return None;
    };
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
    (same_ellipse && (total_sweep - std::f64::consts::TAU).abs() <= 1e-5).then_some(&first.ellipse)
}

inventory::submit!(crate::entities::dimension::DimensionBlockBaker(bake_dimension_blocks));

// ── Command stub (kept for future interactive selection mode) ───────────────

#[cfg(test)]
mod tests;
