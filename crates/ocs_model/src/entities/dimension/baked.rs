// Baked dimension geometry and synthesized dimension text.

use super::*;

pub fn baked_dimension_geometry(
    dimension: &Dimension,
    document: &Document,
    annotation_scale: f64,
    arrow1: &ArrowKind,
    arrow2: &ArrowKind,
    // The style's jog height, in text heights.
    jog_height: f64,
) -> DimGeom {
    // Same local frame as the render path: the geometry is f32, so build it
    // around a nearby origin and let `DimGeom::origin` carry it back.
    let source = dimension;
    let origin = dimension_precision_origin(dimension);
    let shifted = (origin != Vector3::ZERO).then(|| shift_dimension(dimension, origin));
    let dimension = shifted.as_ref().unwrap_or(dimension);
    let effective_style = dimension_source_style(document, dimension)
        .map(|style| resolved_dimension_style(style, dimension, document));
    let style = effective_style.as_ref();
    let scale = style
        .map(|style| dimension_style_scale(style, annotation_scale))
        .unwrap_or(1.0);
    let text_height = style
        .map(|style| style.dimtxt * scale)
        .unwrap_or(2.5 * scale);
    let arrow_size_raw = style
        .map(|style| style.dimasz * scale)
        .unwrap_or(0.18 * scale);
    let tick_size = style.map(|style| style.dimtsz * scale).unwrap_or(0.0);
    let arrow_size = (arrow_size_raw as f32).max(0.001);
    let text = dimension_text_layout(dimension, style, text_height, scale, Some(document));
    let moved_text = dimtmove_one_text(dimension, style, text_height, scale, Some(document));
    // Text out on its own leader leaves the dimension line as DIMTMOVE 2 does.
    let text_movement = if moved_text.as_ref().is_some_and(|moved| !moved.lines.is_empty()) {
        2
    } else {
        style.map(|style| style.dimtmove).unwrap_or(0)
    };
    let mut geometry = dimension_geometry(
        dimension,
        arrow1,
        arrow2,
        DimLineParams {
            dimexo: style
                .map(|style| (style.dimexo * scale) as f32)
                .unwrap_or(0.0),
            dimexe: style
                .map(|style| (style.dimexe * scale) as f32)
                .unwrap_or(0.0),
            dimdle: style
                .map(|style| (style.dimdle * scale) as f32)
                .unwrap_or(0.0),
            dimfxl: style
                .map(|style| (style.dimfxl * scale) as f32)
                .unwrap_or(1.0),
            dimfxlon: style.is_some_and(|style| style.dimfxlon),
            dimsoxd: style.is_some_and(|style| style.dimsoxd),
            dimcen: style
                .map(|style| (style.dimcen * scale) as f32)
                .unwrap_or(0.09),
            ticks: tick_size > 1.0e-9
                || (matches!(arrow1, ArrowKind::Tick { .. })
                    && matches!(arrow2, ArrowKind::Tick { .. })),
            tick_ends: [&arrow1, &arrow2]
                .map(|arrow| tick_size > 1.0e-9 || matches!(arrow, ArrowKind::Tick { .. })),
            arrow_len: arrow_size,
            text_width: text.width,
            text_height: text_height as f32,
            constraint: dynamic_constraint_dimension(dimension),
            dimatfit: style.map(|style| style.dimatfit).unwrap_or(3),
            dimtix: style.is_some_and(|style| style.dimtix),
            dimtofl: style.is_some_and(|style| style.dimtofl),
            flip1: dimension.base().flip_arrow1,
            flip2: dimension.base().flip_arrow2,
            text_position: text.position,
            horizontal_text: text.horizontal,
            text_lifted: style.map(|style| style.dimtad).unwrap_or(1) != 0
                || text_splits_at_line(dimension),
            text_below: style.is_some_and(|style| style.dimtad == 4),
            text_movement,
            text_break: text.break_box,
            leader_anchor: stored_text_point(dimension)
                .filter(|point| {
                    style.is_some_and(|style| style.dimtmove == 1)
                        || radial_hook_point(dimension, style, *point, text_height)
                })
                .map(vec3_local),
        },
        SuppressFlags {
            ext1: style.is_some_and(|style| style.dimse1),
            ext2: style.is_some_and(|style| style.dimse2),
            dim1: style.is_some_and(|style| style.dimsd1),
            dim2: style.is_some_and(|style| style.dimsd2),
        },
    );
    geometry.origin = origin;
    if !style.is_some_and(|style| style.dimse1) {
        if let Some(points) = crate::entities::dimension::radial_source::radial_extension_points(
            document,
            dimension.base().common.handle,
            style.map(|style| style.dimexo * scale).unwrap_or(0.0),
            style.map(|style| style.dimexe * scale).unwrap_or(0.0),
        ) {
            let points: Vec<_> = points
                .into_iter()
                .map(|point| vec3_local(point_from_origin(point, origin)))
                .collect();
            add_polyline(&mut geometry.ext_lines, &points);
        }
    }
    if let Some(moved) = moved_text {
        for (start, end) in moved.lines {
            add_segment(&mut geometry.dim_lines, vec3_local(start), vec3_local(end));
        }
    } else if style.is_some_and(|style| style.dimtmove == 1) {
        if let Some((anchor, endpoint, under_text)) = dimtmove_leader_endpoints(dimension, text) {
            if under_text || anchor.distance(endpoint) > text_height as f32 {
                add_segment_with_text_break(
                    &mut geometry.dim_lines,
                    anchor,
                    endpoint,
                    text.break_box,
                );
            }
        }
    }
    if let Some(point) = dimension_jog_point(source) {
        let jog_angle = style
            .map(|style| style.dimjogang as f32)
            .unwrap_or(std::f32::consts::FRAC_PI_4);
        let rise = (jog_angle * 0.5).tan().abs().max(0.35);
        apply_dimension_jog(
            &mut geometry.dim_lines,
            vec3_local(point_from_origin(point, origin)),
            vec3_local(dimension.base().normal),
            (jog_height * text_height) as f32 * 0.5 / rise,
            jog_angle,
        );
    }
    cut_at_breaks(document, dimension.base().common.handle, origin, &mut geometry);
    geometry
}

/// Leave gaps in the lines of dimension `handle` where its breaks cross them.
fn cut_at_breaks(document: &Document, handle: Handle, origin: Vector3, geometry: &mut DimGeom) {
    apply_dimension_breaks(
        document,
        handle,
        &mut geometry.dim_lines,
        origin,
        None,
    );
    apply_dimension_breaks(
        document,
        handle,
        &mut geometry.ext_lines,
        origin,
        geometry.ext2_start.as_mut(),
    );
}

/// Build measurement text for a saved dimension block.
pub fn baked_dimension_text_entity(
    dim: &Dimension,
    document: &Document,
    anno_scale: f64,
) -> Option<EntityType> {
    let (ent, ..) = baked_dimension_text(dim, document, anno_scale)?;
    let mut ent = ent;
    if let EntityType::Text(t) = &mut ent {
        t.alignment_point = Some(t.insertion_point);
    }
    Some(ent)
}

/// The measurement text of a saved dimension block, with the DIMINSPECT
/// label, rate and frame when the dimension has them.
pub fn baked_dimension_text_entities(
    dim: &Dimension,
    document: &Document,
    anno_scale: f64,
) -> Vec<EntityType> {
    let Some((ent, gap, tolerance)) = baked_dimension_text(dim, document, anno_scale) else {
        return Vec::new();
    };
    let mut entities = match crate::entities::dim_inspect::read(&dim.base().common.extended_data) {
        Some(inspection) => crate::entities::dim_inspect::layout(&inspection, ent, document, gap),
        None => vec![ent],
    };
    entities.extend(tolerance);
    for ent in &mut entities {
        if let EntityType::Text(t) = ent {
            t.alignment_point = Some(t.insertion_point);
        }
    }
    entities
}

/// The measurement text entity and the scaled DIMGAP of a saved dimension, and
/// the deviations beside it: an entity of their own, as they are on screen.
fn baked_dimension_text(
    dim: &Dimension,
    document: &Document,
    anno_scale: f64,
) -> Option<(EntityType, f64, Option<EntityType>)> {
    let effective_style = dimension_source_style(document, dim)
        .map(|style| resolved_dimension_style(style, dim, document));
    let style = effective_style.as_ref();
    let dim_scale = style
        .map(|style| dimension_style_scale(style, anno_scale))
        .unwrap_or(1.0);
    let dim_txt = style
        .map(|s| s.dimtxt * dim_scale)
        .unwrap_or(2.5 * dim_scale);
    let gap = style.map(|s| s.dimgap.abs()).unwrap_or(0.0) * dim_scale;
    // The angular frame uses local f32 points. Place the label in the same
    // frame as the arc cutout before restoring the world coordinates.
    if matches!(dim, Dimension::Angular2Ln(_)) {
        let origin = dimension_precision_origin(dim);
        if origin != Vector3::ZERO {
            let local = shift_dimension(dim, origin);
            let mut text = dimension_text_entity(&local, dim_txt, style, document, dim_scale)?;
            crate::entities::dispatch::apply_transform(
                &mut text,
                &crate::entities::transform::EntityTransform::Translate(DVec3::new(
                    origin.x, origin.y, origin.z,
                )),
            );
            let tolerance = dimension_tolerance_entity(dim, style, &text, dim_txt);
            return Some((text, gap, tolerance));
        }
    }
    let text = dimension_text_entity(dim, dim_txt, style, document, dim_scale)?;
    let tolerance = dimension_tolerance_entity(dim, style, &text, dim_txt);
    Some((text, gap, tolerance))
}

pub fn baked_arc_length_symbol_points(
    dim: &Dimension,
    document: &Document,
    anno_scale: f64,
) -> Vec<Vector3> {
    if !matches!(dim, Dimension::Arc(_)) {
        return Vec::new();
    }
    let style = dimension_source_style(document, dim);
    let dim_scale = style
        .map(|style| {
            if style.dimscale > 1.0e-6 {
                style.dimscale
            } else {
                anno_scale
            }
        })
        .unwrap_or(1.0);
    let text_height = style
        .map(|style| style.dimtxt * dim_scale)
        .unwrap_or(2.5 * dim_scale);
    let symbol_position = crate::entities::dim_override::int(
        &dim.base().common.extended_data,
        crate::entities::dim_override::DIMARCSYM,
    )
    .or_else(|| style.map(|style| style.dimarcsym))
    .unwrap_or(0);

    arc_length_symbol_points(
        dim,
        style,
        text_height,
        dim_scale,
        symbol_position,
        Some(document),
    )
    .unwrap_or_default()
    .into_iter()
    .map(|point| Vector3::new(point.x as f64, point.y as f64, point.z as f64))
    .collect()
}

pub fn dimension_text_grip_position(
    dim: &Dimension,
    document: &Document,
    anno_scale: f64,
) -> Option<Vector3> {
    // A stored text point is where the text is drawn; the grip goes there.
    if let Some(p) = stored_text_point(dim) {
        return Some(p);
    }
    if let Some((local, normal)) = dimension_in_ocs(dim) {
        return dimension_text_grip_position(&local, document, anno_scale)
            .map(|position| point_from_dimension_ocs(position, normal));
    }

    // For automatic text, use the same text-building path used by the
    // dimension picture so the grip follows the actual DIMSTYLE placement,
    // including annotation scaling and fit behaviour.
    match baked_dimension_text_entity(dim, document, anno_scale)? {
        EntityType::Text(text) => Some(text.insertion_point),
        EntityType::MText(text) => Some(text.insertion_point),
        _ => None,
    }
}
