//! Dimensions as plain objects: exploding one, and baking the picture block of one.

use super::*;

/// Convert a Dimension entity into Lines (geometry) + Text (label).
/// A NULL-handle line segment for a baked dimension block.
pub(super) fn dim_seg(a: Vector3, b: Vector3, common: &document::entities::EntityCommon) -> EntityType {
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
        fill.as_chunks::<3>().0.iter().any(|triangle| {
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
        fill.as_chunks::<3>()
            .0
            .iter()
            .map(|triangle| {
                let [a, b, c] = triangle.map(point);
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
pub(super) fn join_collinear(mut pieces: Vec<([f32; 3], [f32; 3])>) -> Vec<([f32; 3], [f32; 3])> {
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
pub(super) fn dim_common(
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

pub(super) fn with_dim_linetype(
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
