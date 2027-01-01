//! The arrowhead a block draws: the built-in one of its name, or the members of
//! the block itself.

use super::*;

pub fn arrow_from_block(
    doc: &Document,
    handle: document::types::Handle,
    dimasz: f32,
) -> ArrowKind {
    arrow_from_block_with_deferred_hatch(doc, handle, dimasz, false)
}

pub fn arrow_from_block_with_deferred_hatch(
    doc: &Document,
    handle: document::types::Handle,
    dimasz: f32,
    defer_hatch: bool,
) -> ArrowKind {
    if handle.is_null() {
        return arrow_from_block_name(None, dimasz);
    }
    let Some(record) = doc.block_records.iter().find(|b| b.handle == handle) else {
        return arrow_from_block_name(None, dimasz);
    };
    if let Some(arrow) = builtin_arrow_from_block_name(&record.name, dimasz) {
        // AutoCAD writes "_None" empty, but it draws whatever the block
        // holds: some drawings define "_NONE" as a small circle.
        if matches!(arrow, ArrowKind::None) && !record.entity_handles.is_empty() {
            return custom_arrow_from_block(doc, record, dimasz, defer_hatch).unwrap_or(arrow);
        }
        return arrow;
    }
    custom_arrow_from_block(doc, record, dimasz, defer_hatch)
        .unwrap_or_else(|| arrow_from_block_name(None, dimasz))
}

/// One wire per arrowhead and colour for the arrow-block members that keep a
/// colour of their own. What frames a fill has no weight, as on the arrowhead
/// itself. `alpha` is the opacity of the object the arrow belongs to.
pub fn own_colour_arrow_wires(
    parts: &[ArrowPart],
    name: &str,
    selected: bool,
    line_weight_px: f32,
    alpha: f32,
    lift: &dyn Fn(&[f32; 3]) -> [f64; 3],
) -> Vec<WireModel> {
    let mut wires = Vec::new();
    for part in parts {
        let [r, g, b, _] = crate::display::tess_util::aci_to_rgba(&part.color);
        let (edges, strokes) =
            crate::display::dim_geom::split_fill_edges(&part.lines, &part.fill);
        let mut push = |points: &[[f32; 3]], fill: &[[f32; 3]], line_weight_px: f32| {
            if points.is_empty() && fill.is_empty() {
                return;
            }
            let (points, points_low) = points_to_ds(points.iter().map(lift).collect::<Vec<_>>());
            let (fill_tris, fill_tris_low) = points_to_ds(fill.iter().map(lift).collect::<Vec<_>>());
            wires.push(WireModel {
                name: name.to_string().into(),
                color: if selected { WireModel::SELECTED } else { [r, g, b, alpha] },
                selected,
                line_weight_px,
                aci: own_colour_index(&part.color),
                geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                    points: points.into(),
                    points_low: points_low.into(),
                    extras: crate::display::wire_model::WireExtras {
                        fill_tris,
                        fill_tris_low,
                        element_color: Some(part.color),
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                }),
                ..Default::default()
            });
        };
        push(&strokes, &part.fill, line_weight_px);
        push(&edges, &[], 0.0);
    }
    wires
}

/// The plot pen of an explicit colour; a true colour has none.
pub fn own_colour_index(colour: &document::types::Color) -> u8 {
    match colour {
        document::types::Color::Index(index) => *index,
        _ => 0,
    }
}

fn custom_arrow_from_block(
    doc: &Document,
    record: &document::tables::BlockRecord,
    dimasz: f32,
    defer_hatch: bool,
) -> Option<ArrowKind> {
    if record.is_layout()
        || record.is_model_space()
        || record.is_paper_space()
        || record.flags.is_xref
        || record.flags.is_xref_overlay
    {
        return None;
    }

    use document::types::Color;
    let depths = crate::scene::slot_table::DrawDepthMap::default();
    let graph = crate::scene::render_graph::RenderSceneGraph::new(doc, None, None, true, &depths);
    let block_use = crate::scene::render_graph::block_use_from_handle(
        doc,
        record.handle,
        crate::entities::block_ref::BlockRole::ArrowHead,
        document::types::Vector3::ZERO,
    )?;
    let mut lines = Vec::new();
    let mut fill = Vec::new();
    let mut parts: Vec<ArrowPart> = Vec::new();
    let mut deferred_hatch = false;
    graph.walk_block_use(
        &block_use,
        record.handle,
        |_, _| true,
        |entity, context| {
            if defer_hatch && matches!(entity, EntityType::Hatch(_)) {
                deferred_hatch = true;
                return;
            }
            let mut placed = entity.clone();
            crate::entities::transform::place_entity(&mut placed, &context.transform);
            let color = entity.common().color;
            if !matches!(color, Color::Index(1..=255) | Color::Rgb { .. }) {
                append_custom_arrow_leaf(doc, &placed, &mut lines, &mut fill);
                return;
            }
            let at = parts.iter().position(|part| part.color == color).unwrap_or_else(|| {
                parts.push(ArrowPart { color, lines: Vec::new(), fill: Vec::new() });
                parts.len() - 1
            });
            let part = &mut parts[at];
            append_custom_arrow_leaf(doc, &placed, &mut part.lines, &mut part.fill);
        },
    );
    parts.retain(|part| !part.lines.is_empty() || !part.fill.is_empty());
    if lines.is_empty() && fill.is_empty() && parts.is_empty() && !deferred_hatch {
        None
    } else {
        Some(ArrowKind::Custom {
            size: dimasz,
            lines,
            fill,
            parts,
        })
    }
}

fn append_custom_arrow_leaf(
    doc: &Document,
    entity: &EntityType,
    lines: &mut Vec<[f32; 3]>,
    fill: &mut Vec<[f32; 3]>,
) {
    match entity {
        EntityType::Block(_)
        | EntityType::BlockEnd(_)
        | EntityType::AttributeDefinition(_)
        | EntityType::Dimension(_)
        | EntityType::Leader(_)
        | EntityType::MultiLeader(_)
        | EntityType::Insert(_) => return,
        EntityType::Hatch(hatch) => {
            append_custom_hatch_geometry(hatch, document::types::Vector3::ZERO, lines, fill);
            return;
        }
        _ => {}
    }

    let wires = tessellate(
        doc,
        entity.common().handle,
        entity,
        WireDraw { force_text_strokes: true, ..WireDraw::new([1.0; 4], [0.0, 0.0, 0.0, 1.0]) },
    );
    for wire in wires {
        // A wide polyline's width rides on the wire as a GPU band; an arrow
        // keeps only geometry, so turn the band into fill or it draws hairline.
        // (#1130)
        if wire.world_width > 0.0 || wire.taper_widths.iter().any(|width| *width > 0.0) {
            append_custom_band(&wire, fill);
        } else {
            append_custom_wire_points(
                &wire.points,
                &wire.points_low,
                document::types::Vector3::ZERO,
                lines,
            );
        }
        append_custom_fill_points(
            &wire.fill_tris,
            &wire.fill_tris_low,
            document::types::Vector3::ZERO,
            fill,
        );
    }
}

fn append_custom_hatch_geometry(
    hatch: &document::entities::Hatch,
    base: document::types::Vector3,
    lines: &mut Vec<[f32; 3]>,
    fill: &mut Vec<[f32; 3]>,
) {
    use lyon_tessellation::math::point;
    use lyon_tessellation::path::Path;
    use lyon_tessellation::{
        BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, VertexBuffers,
    };

    let Some(model) = crate::scene::Scene::hatch_model_from_dxf(hatch, [1.0; 4]) else {
        return;
    };

    if matches!(
        &model.pattern,
        crate::display::hatch_model::HatchPattern::Pattern(_)
    ) {
        let z = -base.z as f32;
        for [start, end] in model.pattern_segments() {
            if !lines.is_empty() && !lines.last().is_some_and(|point| point[0].is_nan()) {
                lines.push([f32::NAN; 3]);
            }
            lines.push([(start[0] - base.x) as f32, (start[1] - base.y) as f32, z]);
            lines.push([(end[0] - base.x) as f32, (end[1] - base.y) as f32, z]);
        }
        return;
    }

    let mut builder = Path::builder();
    let mut ring: Vec<[f32; 2]> = Vec::new();
    let mut finish_ring = |ring: &mut Vec<[f32; 2]>| {
        if ring.len() >= 3 {
            builder.begin(point(ring[0][0], ring[0][1]));
            for p in &ring[1..] {
                builder.line_to(point(p[0], p[1]));
            }
            builder.end(true);
        }
        ring.clear();
    };
    for &[x, y] in model.boundary.iter() {
        if x.is_nan() || y.is_nan() {
            finish_ring(&mut ring);
            continue;
        }
        ring.push([
            (model.world_origin[0] + x as f64 - base.x) as f32,
            (model.world_origin[1] + y as f64 - base.y) as f32,
        ]);
    }
    finish_ring(&mut ring);

    let mut geometry: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
    let mut tessellator = FillTessellator::new();
    if tessellator
        .tessellate_path(
            &builder.build(),
            &FillOptions::default().with_fill_rule(FillRule::EvenOdd),
            &mut BuffersBuilder::new(&mut geometry, |vertex: FillVertex| {
                vertex.position().to_array()
            }),
        )
        .is_err()
    {
        return;
    }
    let z = -base.z as f32;
    fill.extend(
        geometry
            .indices
            .iter()
            .filter_map(|&index| geometry.vertices.get(index as usize))
            .map(|&[x, y]| [x, y, z]),
    );
}

/// Triangles covering a wide polyline's band, one quad per segment.
// ponytail: no join wedges at corners; add miters if a thick arrow shows notches.
fn append_custom_band(wire: &WireModel, fill: &mut Vec<[f32; 3]>) {
    let at = |index: usize| {
        let point = wire.points[index];
        let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
        (!point[0].is_nan()).then(|| {
            [
                point[0] as f64 + low[0] as f64,
                point[1] as f64 + low[1] as f64,
                point[2] as f64 + low[2] as f64,
            ]
        })
    };
    let half = |index: usize| {
        wire.taper_widths
            .get(index)
            .copied()
            .unwrap_or(wire.world_width)
            .max(0.0) as f64
            * 0.5
    };
    for index in 0..wire.points.len().saturating_sub(1) {
        let (Some(a), Some(b)) = (at(index), at(index + 1)) else {
            continue;
        };
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        if length <= 0.0 {
            continue;
        }
        let (nx, ny) = (-dy / length, dx / length);
        let (ha, hb) = (half(index), half(index + 1));
        let corner = |p: [f64; 3], h: f64, side: f64| {
            [
                (p[0] + nx * h * side) as f32,
                (p[1] + ny * h * side) as f32,
                p[2] as f32,
            ]
        };
        let quad = [
            corner(a, ha, 1.0),
            corner(a, ha, -1.0),
            corner(b, hb, -1.0),
            corner(b, hb, 1.0),
        ];
        fill.extend([quad[0], quad[1], quad[2], quad[0], quad[2], quad[3]]);
    }
}

fn append_custom_wire_points(
    points: &[[f32; 3]],
    points_low: &crate::display::point_residuals::PointResiduals,
    base: document::types::Vector3,
    out: &mut Vec<[f32; 3]>,
) {
    if points.is_empty() {
        return;
    }
    if !out.is_empty() && !out.last().is_some_and(|p| p[0].is_nan()) {
        out.push([f32::NAN; 3]);
    }
    for (index, point) in points.iter().enumerate() {
        if point[0].is_nan() {
            if !out.last().is_some_and(|p| p[0].is_nan()) {
                out.push([f32::NAN; 3]);
            }
            continue;
        }
        let low = points_low.get(index).unwrap_or([0.0; 3]);
        out.push([
            (point[0] as f64 + low[0] as f64 - base.x) as f32,
            (point[1] as f64 + low[1] as f64 - base.y) as f32,
            (point[2] as f64 + low[2] as f64 - base.z) as f32,
        ]);
    }
}

fn append_custom_fill_points(
    points: &[[f32; 3]],
    points_low: &[[f32; 3]],
    base: document::types::Vector3,
    out: &mut Vec<[f32; 3]>,
) {
    for (index, point) in points.iter().enumerate() {
        let low = points_low.get(index).copied().unwrap_or([0.0; 3]);
        out.push([
            (point[0] as f64 + low[0] as f64 - base.x) as f32,
            (point[1] as f64 + low[1] as f64 - base.y) as f32,
            (point[2] as f64 + low[2] as f64 - base.z) as f32,
        ]);
    }
}

#[cfg(test)]
mod external_arrow_tests {
    use super::*;
    #[test]
    fn an_external_dependent_ordinary_block_remains_a_custom_arrow() {
        let mut doc = Document::new();
        let mut record = document::tables::BlockRecord::new("XREF|ARROW");
        record.handle = doc.allocate_handle();
        let handle = record.handle;
        doc.block_records.add(record).unwrap();
        let mut line = document::entities::Line::from_coords(-1., 0., 0., 0., 0., 0.);
        line.common.owner_handle = handle;
        doc.add_entity(EntityType::Line(line)).unwrap();
        assert!(custom_arrow_from_block(
            &doc,
            doc.block_records.get("XREF|ARROW").unwrap(),
            1.,
            false
        )
        .is_some());
        doc.block_records
            .get_mut("XREF|ARROW")
            .unwrap()
            .flags
            .is_external = true;
        assert!(custom_arrow_from_block(
            &doc,
            doc.block_records.get("XREF|ARROW").unwrap(),
            1.,
            false
        )
        .is_some());
    }
}
