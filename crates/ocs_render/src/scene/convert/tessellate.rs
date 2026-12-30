// Tessellation — convert document EntityType to GPU-ready WireModel or MeshModel.
//
// Flow:
//   EntityType
//     ↓  acad_to_render::convert()
//   RenderEntity  { object: RenderObject, snap_pts, tangent_geoms, key_vertices }
//     ↓
//   RenderObject::Lines → WireModel
//   RenderObject::Dot   → WireModel (a dot sized in pixels)
//   RenderObject::Text  → WireModel (glyph strokes) + SDF quads
//   RenderObject::Text      → one WireModel per glyph stroke (elevation from entity Z)
//
// Entities not handled by acad_to_render (Viewport, Insert, Hatch, Ole2Frame)
// are tessellated by the FallbackTess fallback_geometry() path.

use crate::scene::convert::leader_tess::LeaderTess;
use document::types::Color as AcadColor;
use document::{Document, EntityType, Handle};
use glam::Vec3;

use crate::display::render_entity::RenderObject;
use crate::scene::convert::media_render::convert;
use crate::display::wire_model::DashClosure;
use crate::display::wire_model::SnapHint;
use crate::display::wire_model::TangentGeom;
use crate::display::wire_model::WireModel;
pub use crate::display::dim_geom::{
    append_arrow, arrow_from_block_name, builtin_arrow_from_block_name, ArrowKind, ArrowPart,
    DimGeom,
};

/// Split an f64 offset-relative coordinate into the double-single (high, low)
/// f32 pair the renderer consumes. `high + low ≈ value` to ~f64 precision; the
/// RTE shader subtracts the eye's own high/low so vertices stay smooth even at
/// coordinates where a plain f32 cast would quantize to half a metre.
#[inline]
fn split_ds(v: f64) -> (f32, f32) {
    let h = v as f32;
    let l = (v - h as f64) as f32;
    (h, l)
}

#[inline]
pub fn split_ds_xyz(x: f64, y: f64, z: f64) -> ([f32; 3], [f32; 3]) {
    let (xh, xl) = split_ds(x);
    let (yh, yl) = split_ds(y);
    let (zh, zl) = split_ds(z);
    ([xh, yh, zh], [xl, yl, zl])
}

fn oriented_text_corners(
    verts: &[crate::display::text_vertex::TextVertex],
    origin: [f64; 2],
    rotation: f64,
    pad: f64,
) -> [[f64; 2]; 4] {
    let (sin_r, cos_r) = rotation.sin_cos();
    let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for vertex in verts {
        let x = vertex.pos[0] as f64 + vertex.pos_low[0] as f64 - origin[0];
        let y = vertex.pos[1] as f64 + vertex.pos_low[1] as f64 - origin[1];
        let local_x = x * cos_r + y * sin_r;
        let local_y = -x * sin_r + y * cos_r;
        bounds[0] = bounds[0].min(local_x);
        bounds[1] = bounds[1].min(local_y);
        bounds[2] = bounds[2].max(local_x);
        bounds[3] = bounds[3].max(local_y);
    }
    let [left, bottom, right, top] = [
        bounds[0] - pad,
        bounds[1] - pad,
        bounds[2] + pad,
        bounds[3] + pad,
    ];
    let to_world = |x: f64, y: f64| {
        [
            origin[0] + x * cos_r - y * sin_r,
            origin[1] + x * sin_r + y * cos_r,
        ]
    };
    [
        to_world(left, bottom),
        to_world(right, bottom),
        to_world(right, top),
        to_world(left, top),
    ]
}

use crate::entities::field::{BOX_ABOVE as FIELD_BOX_ABOVE, BOX_BELOW as FIELD_BOX_BELOW};

/// FIELDDISPLAY boxes: each field's shown text, one box per line it spans,
/// placed from the text layout itself, in the text's own (rotated) frame —
/// MTEXT and multi-line attributes from the layout's character cells, TEXT
/// and single-line attributes from each line's character cells (the
/// shaper's glyph cells for TrueType fonts and shaped scripts, else the
/// stroke font's advances) — so formatting codes, missing glyphs, shaped or
/// right-to-left scripts before a field do not shift it. A box spans the
/// field's character cells along the line and FIELD_BOX_BELOW /
/// FIELD_BOX_ABOVE across it. `None` when the host's fields cannot be
/// located in its text (the whole text is boxed then).
fn field_run_corner_groups(
    document: &document::Document,
    entity: &EntityType,
    stroke_groups: &[crate::display::render_entity::TextStroke],
    anno: f64,
    ref_origin: [f64; 2],
) -> Option<Vec<[[f64; 2]; 4]>> {
    use crate::entities::text_support::{
        mtext_visible_count, resolve_dxf_special_chars, text_char_cells, GlyphBox,
    };
    let handle = entity.common().handle;
    // Field lines as (origin, rotation, [left, baseline, right, height]) in
    // the origin's frame.
    let mut lines: Vec<([f64; 2], f64, [f64; 4])> = Vec::new();
    // Group a field's layout cells by line (a shared baseline).
    let from_cells = |lines: &mut Vec<([f64; 2], f64, [f64; 4])>,
                      cells: &[GlyphBox],
                      text: &str,
                      spans: &[std::ops::Range<usize>],
                      origin: [f64; 2],
                      rotation: f64|
     -> Option<()> {
        for span in spans {
            let first = mtext_visible_count(text.get(..span.start)?);
            let last = mtext_visible_count(text.get(..span.end)?);
            let mut line: Option<[f64; 4]> = None;
            for b in cells.iter().filter(|b| (first..last).contains(&b.vis)) {
                let [l, base, r, top] = b.local.map(|v| v as f64 * anno);
                let h = top - base;
                line = Some(match line {
                    Some(c) if (c[1] - base).abs() <= 1e-3 * h.max(c[3]) => {
                        [c[0].min(l), c[1], c[2].max(r), c[3].max(h)]
                    }
                    Some(c) => {
                        lines.push((origin, rotation, c));
                        [l, base, r, h]
                    }
                    None => [l, base, r, h],
                });
            }
            lines.extend(line.map(|c| (origin, rotation, c)));
        }
        Some(())
    };
    let multiline_attribute = match entity {
        EntityType::AttributeEntity(a) => crate::entities::attribute::attribute_cells(a, document),
        _ => None,
    };
    match entity {
        EntityType::MText(m) => {
            let spans = document::fields::field_spans(document, handle, &m.value)?;
            let cells = crate::entities::mtext::glyph_boxes(m, document);
            from_cells(
                &mut lines,
                &cells,
                &m.value,
                &spans,
                [m.insertion_point.x, m.insertion_point.y],
                m.rotation,
            )?;
        }
        // A multi-line attribute is laid out like MTEXT.
        EntityType::AttributeEntity(a) if multiline_attribute.is_some() => {
            let spans = document::fields::field_spans(document, handle, &a.value)?;
            let (cells, origin, rotation) = multiline_attribute?;
            from_cells(
                &mut lines,
                &cells,
                &a.value,
                &spans,
                origin,
                rotation as f64,
            )?;
        }
        EntityType::Text(_) | EntityType::AttributeEntity(_) => {
            let text = match entity {
                EntityType::Text(t) => &t.value,
                EntityType::AttributeEntity(a) => &a.value,
                _ => return None,
            };
            let spans = document::fields::field_spans(document, handle, text)?;
            // One laid-out line per line of the value that shows anything, in
            // order; the groups with no run are the lines along the letters.
            let mut runs = stroke_groups.iter().filter_map(|g| Some((g, g.run()?)));
            let mut start = 0;
            for line_text in text.split('\n') {
                let range = start..start + line_text.len();
                start = range.end + 1;
                let resolved = resolve_dxf_special_chars(line_text.trim_end_matches('\r'));
                if resolved.is_empty() {
                    continue;
                }
                let (group, run) = runs.next()?;
                let cells = text_char_cells(&run.font, &resolved, run.height, run.width_factor);
                let char_at = |byte: usize| {
                    line_text
                        .get(..byte)
                        .map_or(0, |head| resolve_dxf_special_chars(head).chars().count())
                };
                for span in &spans {
                    let (a, b) = (span.start.max(range.start), span.end.min(range.end));
                    if a >= b {
                        continue;
                    }
                    let picked = cells
                        .get(char_at(a - range.start)..char_at(b - range.start))
                        .unwrap_or_default();
                    let l = picked.iter().map(|c| c.0).fold(f32::INFINITY, f32::min) as f64;
                    let r = picked.iter().map(|c| c.1).fold(f32::NEG_INFINITY, f32::max) as f64;
                    if l.is_finite() && r.is_finite() {
                        // Glyphs scale about the reference origin.
                        let origin = [
                            (group.origin[0] - ref_origin[0]) * anno + ref_origin[0],
                            (group.origin[1] - ref_origin[1]) * anno + ref_origin[1],
                        ];
                        lines.push((
                            origin,
                            run.rotation as f64,
                            [l * anno, 0.0, r * anno, run.height as f64 * anno],
                        ));
                    }
                }
            }
        }
        _ => return None,
    }
    Some(
        lines
            .into_iter()
            .filter(|(_, _, [l, _, r, _])| r > l)
            .map(|(origin, rotation, [l, base, r, h])| {
                let (sin_r, cos_r) = rotation.sin_cos();
                let to_world = |x: f64, y: f64| {
                    [
                        origin[0] + x * cos_r - y * sin_r,
                        origin[1] + x * sin_r + y * cos_r,
                    ]
                };
                let (b, t) = (base - FIELD_BOX_BELOW * h, base + FIELD_BOX_ABOVE * h);
                [
                    to_world(l, b),
                    to_world(r, b),
                    to_world(r, t),
                    to_world(l, t),
                ]
            })
            .collect(),
    )
}

fn oriented_mtext_corner_groups(
    verts: &[crate::display::text_vertex::TextVertex],
    text: &document::MText,
    rotation: f64,
    pad: f64,
    annotation_scale: f64,
) -> Vec<[[f64; 2]; 4]> {
    let columns = &text.column_data;
    let count =
        crate::entities::text_support::clamp_mtext_column_count(columns.column_count) as usize;
    if columns.column_type == 0 || count <= 1 || columns.width <= 0.0 {
        return vec![oriented_text_corners(
            verts,
            [text.insertion_point.x, text.insertion_point.y],
            rotation,
            pad,
        )];
    }

    let width = columns.width * annotation_scale;
    let gutter = columns.gutter * annotation_scale;
    let total_width = width * count as f64 + gutter * count.saturating_sub(1) as f64;
    let anchor = match text.attachment_point {
        document::entities::mtext::AttachmentPoint::TopCenter
        | document::entities::mtext::AttachmentPoint::MiddleCenter
        | document::entities::mtext::AttachmentPoint::BottomCenter => 0.5,
        document::entities::mtext::AttachmentPoint::TopRight
        | document::entities::mtext::AttachmentPoint::MiddleRight
        | document::entities::mtext::AttachmentPoint::BottomRight => 1.0,
        _ => 0.0,
    };
    let block_left = -anchor * total_width;
    let origin = [text.insertion_point.x, text.insertion_point.y];
    let (sin_r, cos_r) = rotation.sin_cos();
    let mut bounds = vec![[f64::MAX, f64::MAX, f64::MIN, f64::MIN]; count];
    for vertex in verts {
        let x = vertex.pos[0] as f64 + vertex.pos_low[0] as f64 - origin[0];
        let y = vertex.pos[1] as f64 + vertex.pos_low[1] as f64 - origin[1];
        let local_x = x * cos_r + y * sin_r;
        let local_y = -x * sin_r + y * cos_r;
        let stride = width + gutter;
        let physical = ((local_x - block_left) / stride)
            .floor()
            .clamp(0.0, count.saturating_sub(1) as f64) as usize;
        bounds[physical][0] = bounds[physical][0].min(local_x);
        bounds[physical][1] = bounds[physical][1].min(local_y);
        bounds[physical][2] = bounds[physical][2].max(local_x);
        bounds[physical][3] = bounds[physical][3].max(local_y);
    }
    let to_world = |x: f64, y: f64| {
        [
            origin[0] + x * cos_r - y * sin_r,
            origin[1] + x * sin_r + y * cos_r,
        ]
    };
    bounds
        .into_iter()
        .filter(|bounds| bounds[0] <= bounds[2] && bounds[1] <= bounds[3])
        .map(|bounds| {
            let [left, bottom, right, top] = [
                bounds[0] - pad,
                bounds[1] - pad,
                bounds[2] + pad,
                bounds[3] + pad,
            ];
            [
                to_world(left, bottom),
                to_world(right, bottom),
                to_world(right, top),
                to_world(left, top),
            ]
        })
        .collect()
}

/// How far around its text a frame without a fill stands, as the scale of a
/// background; a fill takes its frame along at its own (measured).
const FRAME_SCALE: f64 = 1.5;

/// The corners of the boxes behind an MTEXT, `covered` by its background, `pad`
/// larger all around.
fn mtext_background_corners(
    text: &document::MText,
    covered: &[[f32; 4]],
    rotation: f64,
    pad: f64,
    annotation_scale: f64,
) -> Vec<[[f64; 2]; 4]> {
    let (sin_r, cos_r) = rotation.sin_cos();
    let corner = |x: f64, y: f64| {
        [
            text.insertion_point.x + x * cos_r - y * sin_r,
            text.insertion_point.y + x * sin_r + y * cos_r,
        ]
    };
    covered
        .iter()
        .map(|covered| covered.map(|side| f64::from(side) * annotation_scale))
        .map(|[left, bottom, right, top]| {
            [
                corner(left - pad, bottom - pad),
                corner(right + pad, bottom - pad),
                corner(right + pad, top + pad),
                corner(left - pad, top + pad),
            ]
        })
        .collect()
}

/// Opacity of an MTEXT background mask from its transparency (group 441),
/// packed like other DWG transparencies: 0x02 in the top byte marks an
/// explicit alpha in the low byte (255 opaque). Anything else (0, ByLayer,
/// ByBlock) draws the mask opaque. Like a leader's fill, the mask never
/// drops below 10 % so it stays visible.
pub fn mtext_background_opacity(transparency: i32) -> f32 {
    if (transparency as u32) >> 24 != 0x02 {
        return 1.0;
    }
    ((transparency & 0xff) as f32 / 255.0).clamp(0.1, 1.0)
}

pub fn explicit_mtext_background(entity: &EntityType) -> Option<[f32; 4]> {
    let EntityType::MText(text) = entity else {
        return None;
    };
    if text.background_fill_flags & 0x01 == 0 || text.background_fill_flags & 0x02 != 0 {
        return None;
    }
    text.background_color
        .rgb()
        .map(|_| crate::display::tess_util::aci_to_rgba(&text.background_color))
}

pub fn text_contrast_background(entity: &EntityType, canvas: [f32; 4]) -> [f32; 4] {
    explicit_mtext_background(entity).unwrap_or(canvas)
}

/// Split each absolute f64 source point into double-single (high, low) f32
/// buffers in one pass — the relative-to-eye residual the GPU/CPU reconstruct
/// to f64 precision at UTM-scale coordinates.
/// Area centroid of a closed polyline, for the Geometric Center snap.
fn geometric_center(entity: &EntityType) -> Option<glam::DVec3> {
    let closed = match entity {
        EntityType::LwPolyline(p) => p.is_closed && p.vertices.len() >= 3,
        EntityType::Polyline2D(p) => p.is_closed() && p.vertices.len() >= 3,
        _ => false,
    };
    if !closed {
        return None;
    }
    let planar = crate::entities::curve::entity_curve(entity)?;
    let center = planar.curve.enclosed_centroid()?;
    Some(glam::DVec3::from_array(planar.plane.point_at(center)))
}

/// doc(hidden) public only so `benches/wires_rebuild_stages.rs` can time the
/// production double-single split stage in isolation.
#[doc(hidden)]
pub fn points_to_ds(src: impl IntoIterator<Item = [f64; 3]>) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let it = src.into_iter();
    let (lo, hi) = it.size_hint();
    let cap = hi.unwrap_or(lo);
    if cap == 0 {
        return (Vec::new(), Vec::new());
    }
    let mut high = Vec::with_capacity(cap);
    let mut low = Vec::with_capacity(cap);
    for [x, y, z] in it {
        if x.is_nan() {
            // Wire-model NaN-separator: keep both buffers index-paired.
            high.push([f32::NAN; 3]);
            low.push([0.0; 3]);
            continue;
        }
        let (h, l) = split_ds_xyz(x, y, z);
        high.push(h);
        low.push(l);
    }
    (high, low)
}

fn polyline_segment_widths(entity: &EntityType) -> Vec<(f32, f32)> {
    match entity {
        EntityType::LwPolyline(p) => {
            let count = p.vertices.len();
            let seg_count = if p.is_closed {
                count
            } else {
                count.saturating_sub(1)
            };
            let c = p.constant_width;
            (0..seg_count)
                .map(|i| {
                    let v = &p.vertices[i];
                    let (sw, ew) = if v.start_width > 1e-9 || v.end_width > 1e-9 {
                        (v.start_width, v.end_width)
                    } else {
                        (c, c)
                    };
                    (sw as f32, ew as f32)
                })
                .collect()
        }
        EntityType::Polyline2D(p) => {
            let filtered = crate::entities::polyline::drawn_vertices2d(p);
            let verts: &[document::entities::Vertex2D] = filtered.as_deref().unwrap_or(&p.vertices);
            let count = verts.len();
            let seg_count = if p.is_closed() {
                count
            } else {
                count.saturating_sub(1)
            };
            let def_start = p.start_width;
            let def_end = p.end_width;
            (0..seg_count)
                .map(|i| {
                    let v = &verts[i];
                    let (sw, ew) = if v.start_width > 1e-9 || v.end_width > 1e-9 {
                        (v.start_width, v.end_width)
                    } else {
                        (def_start, def_end)
                    };
                    (sw as f32, ew as f32)
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// A dashed polyline with arcs stays one wire, so its pattern runs along the
/// whole path instead of restarting at each arc. A wide one keeps the bands the
/// arc pipeline draws for it.
fn polyline_walks_one_dash_path(
    entity: &EntityType,
    document: &Document,
    pattern_length: f32,
) -> bool {
    pattern_length > 1e-6
        && polyline_band_width(entity, document.header.fill_mode) <= 0.0
        && polyline_max_width(entity) <= 1e-9
}

/// A 3D polyline's wire `points` as its linetype runs along them
/// (LINETYPE3DPLINE 1): without linetype generation the pattern starts
/// again at each vertex, so each segment is a run of its own. A fit
/// polyline, one with linetype generation, and every one with
/// LINETYPE3DPLINE 2 runs on as one. The flag
/// says the runs restart (the wire's `plinegen` off).
fn polyline3d_dash_runs(
    entity: &EntityType,
    points: Vec<[f64; 3]>,
    pattern_length: f32,
    display_options: &crate::scene::cache::block_cache::DisplayOptions,
) -> (Vec<[f64; 3]>, bool) {
    let EntityType::Polyline3D(polyline) = entity else {
        return (points, false);
    };
    let fitted = polyline.flags.spline_fit
        || polyline.smooth_type != document::entities::polyline3d::SmoothSurfaceType::None;
    if display_options.linetype_3d_pline != 1
        || pattern_length <= 1e-6
        || polyline.flags.linetype_continuous
        || fitted
        || points.len() < 3
        || points.iter().any(|p| !p[0].is_finite())
    {
        return (points, false);
    }
    let mut runs = Vec::with_capacity(points.len() * 3);
    for (index, pair) in points.windows(2).enumerate() {
        if index > 0 {
            runs.push([f64::NAN; 3]);
        }
        runs.extend_from_slice(pair);
    }
    (runs, true)
}

/// How a dash pattern closes around this entity's wire `points`.
pub fn dash_closure_of(
    entity: &EntityType,
    key_vertices: &[[f64; 3]],
    points: impl Iterator<Item = [f64; 3]>,
) -> DashClosure {
    let closed_polyline = match entity {
        EntityType::Circle(_) => return DashClosure::Curve,
        EntityType::Ellipse(ellipse) if ellipse.is_full() => return DashClosure::Curve,
        // Endless both ways: the pattern starts at the point the line is given
        // by. The ends it is drawn to are not ends to align on.
        EntityType::Ray(_) | EntityType::XLine(_) => {
            let Some(base) = key_vertices.first() else {
                return DashClosure::Open;
            };
            let off = |p: &[f64; 3]| (0..3).map(|i| (p[i] - base[i]).abs()).sum::<f64>();
            let nearest = points
                .enumerate()
                .min_by(|(_, a), (_, b)| off(a).total_cmp(&off(b)));
            return DashClosure::Polyline {
                start: nearest.map_or(0, |(index, _)| index as u32),
            };
        }
        EntityType::LwPolyline(polyline) => polyline.is_closed && polyline.plinegen,
        EntityType::Polyline2D(polyline) => {
            polyline.is_closed()
                && polyline.flags.bits()
                    & document::entities::PolylineFlags::LINETYPE_CONTINUOUS.bits()
                    != 0
        }
        _ => false,
    };
    let Some(second) = key_vertices.get(1).filter(|_| closed_polyline) else {
        return DashClosure::Open;
    };
    points
        .enumerate()
        .skip(1)
        .find(|(_, p)| {
            (p[0] - second[0]).abs() < 1e-4
                && (p[1] - second[1]).abs() < 1e-4
                && (p[2] - second[2]).abs() < 1e-4
        })
        .map_or(DashClosure::Open, |(index, _)| DashClosure::Polyline {
            start: index as u32,
        })
}

fn split_mixed_polyline(
    tangent_geoms: &[TangentGeom],
    key_vertices: &[[f64; 3]],
    name: &str,
    color: [f32; 4],
    selected: bool,
    pattern_length: f32,
    pattern: [f32; 8],
    line_weight_px: f32,
    snap_pts: Vec<(glam::DVec3, SnapHint)>,
    point_marker: Option<crate::display::wire_model::PointMarker>,
    plinegen: bool,
    seg_widths: &[(f32, f32)],
    global_world_width: f32,
    mut pick_tris: Vec<[f32; 3]>,
    mut pick_tris_low: Vec<[f32; 3]>,
) -> Vec<WireModel> {
    let mut out = Vec::new();

    // Batch constant-width arcs by `(is_analytic, width_bits)` so a polyline
    // with hundreds of bulged segments stays 1-2 WireModels instead of one per
    // segment, while tapered arcs keep individual per-vertex `taper_widths`
    // and non-analytical arcs (huge radius / ultra-flat sweep) fall back to
    // `wire.wgsl` without dragging normal arcs off `circle_gpu`.
    struct ArcBatch {
        is_analytic: bool,
        width_bits: u32,
        world_width: f32,
        points: Vec<[f32; 3]>,
        points_low: Vec<[f32; 3]>,
        tangent_geoms: Vec<TangentGeom>,
    }
    let mut arc_batches: Vec<ArcBatch> = Vec::new();

    // Emit arc segments (batched when uniform-width, individual when tapered)
    for (i, tg) in tangent_geoms.iter().enumerate() {
        if let TangentGeom::Arc {
            center,
            axis_x,
            axis_y,
            radius,
            start_angle,
            end_angle,
        } = *tg
        {
            let (sw, ew) = if let Some(&(w0, w1)) = seg_widths.get(i) {
                (w0, w1)
            } else if global_world_width > 1e-9 {
                (global_world_width, global_world_width)
            } else {
                (0.0, 0.0)
            };

            // Check if the CCW start_angle of this TangentGeom::Arc corresponds
            // to the segment's end vertex (clockwise bulge arc in CAD where
            // bulge_arc_to_tangent inverted start_angle and end_angle to enforce CCW).
            let (p_seg_start, p_seg_end) = if i + 1 < key_vertices.len() {
                (key_vertices[i], key_vertices[i + 1])
            } else if !key_vertices.is_empty() {
                (
                    key_vertices[i % key_vertices.len()],
                    key_vertices[(i + 1) % key_vertices.len()],
                )
            } else {
                ([0.0; 3], [0.0; 3])
            };

            let p_sa = [
                center[0]
                    + radius * (start_angle.cos() * axis_x[0] + start_angle.sin() * axis_y[0]),
                center[1]
                    + radius * (start_angle.cos() * axis_x[1] + start_angle.sin() * axis_y[1]),
                center[2]
                    + radius * (start_angle.cos() * axis_x[2] + start_angle.sin() * axis_y[2]),
            ];
            let is_reversed = if !key_vertices.is_empty() {
                let d_start_sq = (p_sa[0] - p_seg_start[0]).powi(2)
                    + (p_sa[1] - p_seg_start[1]).powi(2)
                    + (p_sa[2] - p_seg_start[2]).powi(2);
                let d_end_sq = (p_sa[0] - p_seg_end[0]).powi(2)
                    + (p_sa[1] - p_seg_end[1]).powi(2)
                    + (p_sa[2] - p_seg_end[2]).powi(2);
                d_end_sq < d_start_sq
            } else {
                false
            };

            let (w_at_sa, w_at_ea) = if is_reversed { (ew, sw) } else { (sw, ew) };

            let n = 16;
            let mut points = Vec::with_capacity(n + 1);
            let mut points_low = Vec::with_capacity(n + 1);
            let mut arc_widths = Vec::with_capacity(n + 1);
            let sweep = if end_angle >= start_angle {
                end_angle - start_angle
            } else {
                end_angle - start_angle + std::f64::consts::TAU
            };
            for s in 0..=n {
                let frac = s as f64 / n as f64;
                let ang = start_angle + frac * sweep;
                let (sin_a, cos_a) = ang.sin_cos();
                let x = center[0] + radius * (cos_a * axis_x[0] + sin_a * axis_y[0]);
                let y = center[1] + radius * (cos_a * axis_x[1] + sin_a * axis_y[1]);
                let z = center[2] + radius * (cos_a * axis_x[2] + sin_a * axis_y[2]);
                let (h, l) = split_ds_xyz(x, y, z);
                points.push(h);
                points_low.push(l);
                arc_widths.push(w_at_sa + (w_at_ea - w_at_sa) * frac as f32);
            }

            let is_tapered = (w_at_sa - w_at_ea).abs() > 1e-6;
            let world_width = sw.max(ew);

            if !is_tapered {
                let is_analytic = crate::scene::pipeline::circle_gpu::is_analytic_arc(
                    radius,
                    start_angle,
                    end_angle,
                );
                let width_bits = if world_width == 0.0 {
                    0.0f32.to_bits()
                } else {
                    world_width.to_bits()
                };
                if let Some(batch) = arc_batches
                    .iter_mut()
                    .find(|b| b.is_analytic == is_analytic && b.width_bits == width_bits)
                {
                    batch.points.push([f32::NAN; 3]);
                    batch.points_low.push([0.0; 3]);
                    batch.points.extend(points);
                    batch.points_low.extend(points_low);
                    batch.tangent_geoms.push(tg.clone());
                } else {
                    arc_batches.push(ArcBatch {
                        is_analytic,
                        width_bits,
                        world_width,
                        points,
                        points_low,
                        tangent_geoms: vec![tg.clone()],
                    });
                }
                continue;
            }

            let (arc_pt, arc_ptl) = if out.is_empty() && !pick_tris.is_empty() {
                (
                    std::mem::take(&mut pick_tris),
                    std::mem::take(&mut pick_tris_low),
                )
            } else {
                (Vec::new(), Vec::new())
            };

            out.push(WireModel {
                world_width,
                name: name.into(),
                color,
                selected,
                line_weight_px,
                style: crate::display::wire_model::WireStyle {
                    pattern_length,
                    pattern,
                    ..Default::default()
                }
                .into_optional(),
                geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                    points: points.into(),
                    points_low: points_low.into(),
                    extras: crate::display::wire_model::WireExtras {
                        tangent_geoms: vec![tg.clone()],
                        taper_widths: arc_widths,
                        pick_tris: arc_pt,
                        pick_tris_low: arc_ptl,
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
    }

    for batch in arc_batches {
        let (arc_pt, arc_ptl) = if out.is_empty() && !pick_tris.is_empty() {
            (
                std::mem::take(&mut pick_tris),
                std::mem::take(&mut pick_tris_low),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        out.push(WireModel {
            world_width: batch.world_width,
            name: name.into(),
            color,
            selected,
            line_weight_px,
            style: crate::display::wire_model::WireStyle {
                pattern_length,
                pattern,
                ..Default::default()
            }
            .into_optional(),
            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                points: batch.points.into(),
                points_low: batch.points_low.into(),
                extras: crate::display::wire_model::WireExtras {
                    tangent_geoms: batch.tangent_geoms,
                    pick_tris: arc_pt,
                    pick_tris_low: arc_ptl,
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        });
    }

    // Collect straight lines into a line wire
    let mut straight_pts: Vec<[f64; 3]> = Vec::new();
    let mut straight_widths: Vec<f32> = Vec::new();
    let mut straight_tangents: Vec<TangentGeom> = Vec::new();
    let mut last_end: Option<[f64; 3]> = None;
    let mut last_end_w: f32 = 0.0;

    for (i, tg) in tangent_geoms.iter().enumerate() {
        if let TangentGeom::Line { p1, p2 } = tg {
            straight_tangents.push(tg.clone());
            let p_start = if i + 1 < key_vertices.len()
                && (key_vertices[i][0] as f32 - p1[0]).abs() < 1e-3
                && (key_vertices[i][1] as f32 - p1[1]).abs() < 1e-3
                && (key_vertices[i][2] as f32 - p1[2]).abs() < 1e-3
            {
                key_vertices[i]
            } else {
                [p1[0] as f64, p1[1] as f64, p1[2] as f64]
            };
            let p_end = if i + 1 < key_vertices.len()
                && (key_vertices[i + 1][0] as f32 - p2[0]).abs() < 1e-3
                && (key_vertices[i + 1][1] as f32 - p2[1]).abs() < 1e-3
                && (key_vertices[i + 1][2] as f32 - p2[2]).abs() < 1e-3
            {
                key_vertices[i + 1]
            } else {
                [p2[0] as f64, p2[1] as f64, p2[2] as f64]
            };
            let (sw, ew) = if let Some(&(w0, w1)) = seg_widths.get(i) {
                (w0, w1)
            } else if global_world_width > 1e-9 {
                (global_world_width, global_world_width)
            } else {
                (0.0, 0.0)
            };
            if !plinegen {
                if !straight_pts.is_empty() {
                    straight_pts.push([f64::NAN; 3]);
                    straight_widths.push(0.0);
                }
                straight_pts.push(p_start);
                straight_widths.push(sw);
                straight_pts.push(p_end);
                straight_widths.push(ew);
            } else {
                if let Some(prev) = last_end {
                    if (prev[0] - p_start[0]).abs() < 1e-7
                        && (prev[1] - p_start[1]).abs() < 1e-7
                        && (prev[2] - p_start[2]).abs() < 1e-7
                        && (last_end_w - sw).abs() < 1e-6
                    {
                        straight_pts.push(p_end);
                        straight_widths.push(ew);
                    } else {
                        straight_pts.push([f64::NAN; 3]);
                        straight_widths.push(0.0);
                        straight_pts.push(p_start);
                        straight_widths.push(sw);
                        straight_pts.push(p_end);
                        straight_widths.push(ew);
                    }
                } else {
                    if !straight_pts.is_empty() {
                        straight_pts.push([f64::NAN; 3]);
                        straight_widths.push(0.0);
                    }
                    straight_pts.push(p_start);
                    straight_widths.push(sw);
                    straight_pts.push(p_end);
                    straight_widths.push(ew);
                }
                last_end = Some(p_end);
                last_end_w = ew;
            }
        } else {
            last_end = None;
        }
    }

    let (line_pts, line_pts_low) = points_to_ds(straight_pts);
    if !line_pts.is_empty() {
        let (pt, ptl) = if !pick_tris.is_empty() {
            (pick_tris, pick_tris_low)
        } else {
            (Vec::new(), Vec::new())
        };
        let line_world_width = straight_widths.iter().copied().fold(0.0f32, f32::max);
        // NaN breaks carry a 0 width; only real points decide whether the
        // band tapers, so a constant-width run keeps its mitered joints.
        let mut real_widths = line_pts
            .iter()
            .zip(&straight_widths)
            .filter(|(p, _)| p[0].is_finite())
            .map(|(_, &w)| w);
        let has_line_taper = real_widths
            .next()
            .is_some_and(|w0| real_widths.any(|w| (w - w0).abs() > 1e-6));
        let taper_widths = if has_line_taper {
            straight_widths
        } else {
            Vec::new()
        };
        out.push(WireModel {
            point_marker: point_marker.map(Box::new),
            world_width: line_world_width,
            name: name.into(),
            color,
            selected,
            line_weight_px,
            plinegen,
            style: crate::display::wire_model::WireStyle {
                pattern_length,
                pattern,
                ..Default::default()
            }
            .into_optional(),
            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                points: line_pts.into(),
                points_low: line_pts_low.into(),
                key_vertices: key_vertices.to_vec(),
                extras: crate::display::wire_model::WireExtras {
                    snap_pts,
                    tangent_geoms: straight_tangents,
                    taper_widths,
                    pick_tris: pt,
                    pick_tris_low: ptl,
                    ..Default::default()
                }
                .into_optional(),
            }),
            ..Default::default()
        });
    } else if let Some(first_arc) = out.first_mut() {
        first_arc.set_snap_pts(snap_pts);
        first_arc.key_vertices = key_vertices.to_vec();
        if first_arc.pick_tris.is_empty() && !pick_tris.is_empty() {
            let geom = first_arc.geom_mut();
            geom.pick_tris = pick_tris;
            geom.pick_tris_low = pick_tris_low;
        }
    }

    // A dashed band leaves its joints open as the dashes fall.
    if pattern_length <= 0.0 {
        let bevels = arc_joint_bevels(tangent_geoms, key_vertices, seg_widths, global_world_width);
        if !bevels.is_empty() {
            let (fill_tris, fill_tris_low) = points_to_ds(bevels);
            out.push(WireModel {
                name: name.into(),
                color,
                selected,
                line_weight_px,
                geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                    extras: crate::display::wire_model::WireExtras {
                        fill_tris,
                        fill_tris_low,
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
    }

    out
}

/// The bands of a line and an arc, or of two arcs, are separate wires that
/// end square at their joint, so a turn there opens a notch on its outer side.
/// A bevel triangle on each side of such a joint closes it (#2200).
fn arc_joint_bevels(
    tangent_geoms: &[TangentGeom],
    key_vertices: &[[f64; 3]],
    seg_widths: &[(f32, f32)],
    global_world_width: f32,
) -> Vec<[f64; 3]> {
    use glam::DVec3;
    let (n, m) = (tangent_geoms.len(), key_vertices.len());
    if n < 2 || m < 2 {
        return Vec::new();
    }
    let vertex = |k: usize| DVec3::from(key_vertices[k % m]);
    let half = |i: usize| {
        let (start, end) = seg_widths
            .get(i)
            .copied()
            .unwrap_or((global_world_width, global_world_width));
        (f64::from(start) * 0.5, f64::from(end) * 0.5)
    };
    // Segment `i`'s direction of travel at its start or end, and its plane
    // normal when it is an arc.
    let direction = |i: usize, at_end: bool| -> Option<(DVec3, Option<DVec3>)> {
        let (a, b) = (vertex(i), vertex(i + 1));
        match tangent_geoms[i] {
            TangentGeom::Line { .. } => Some(((b - a).try_normalize()?, None)),
            TangentGeom::Arc {
                center,
                axis_x,
                axis_y,
                radius,
                start_angle,
                ..
            } => {
                let (c, x, y) = (
                    DVec3::from(center),
                    DVec3::from(axis_x),
                    DVec3::from(axis_y),
                );
                let normal = x.cross(y).try_normalize()?;
                let (sin, cos) = start_angle.sin_cos();
                let first = c + radius * (cos * x + sin * y);
                // The polyline runs the arc clockwise when the arc's own
                // start sits at the segment's end.
                let reversed = first.distance_squared(b) < first.distance_squared(a);
                let at = if at_end { b } else { a };
                let ccw = normal.cross(at - c).try_normalize()?;
                Some((if reversed { -ccw } else { ccw }, Some(normal)))
            }
            _ => None,
        }
    };
    // Joints between consecutive segments, and the last segment to the first
    // where the polyline comes back to its start.
    // ponytail: an open polyline whose ends merely touch is joined there too;
    // pass the closed flag in if that bevel ever shows.
    let closed = m == n || vertex(n).distance_squared(vertex(0)) < 1e-18;
    let joints = (1..n).chain(closed.then_some(n));
    let mut tris = Vec::new();
    for k in joints {
        let (before, after) = (k - 1, k % n);
        let either_arc = [before, after]
            .iter()
            .any(|&i| matches!(tangent_geoms[i], TangentGeom::Arc { .. }));
        if !either_arc {
            continue;
        }
        let (Some((d0, n0)), Some((d1, n1))) = (direction(before, true), direction(after, false))
        else {
            continue;
        };
        // A tangent joint has no notch to close.
        let Some(normal) = n0.or(n1).filter(|_| d0.dot(d1) < 1.0 - 1e-9) else {
            continue;
        };
        let (h0, h1) = (half(before).1, half(after).0);
        if h0 <= 0.0 && h1 <= 0.0 {
            continue;
        }
        let p = vertex(k);
        let (left0, left1) = (normal.cross(d0), normal.cross(d1));
        for side in [1.0, -1.0] {
            tris.extend([p, p + left0 * h0 * side, p + left1 * h1 * side].map(|v| v.to_array()));
        }
    }
    tris
}

fn point_cloud_wires(
    document: &Document,
    handle: Handle,
    entity: &EntityType,
    selected: bool,
    color: [f32; 4],
    line_weight_px: f32,
) -> Option<Vec<WireModel>> {
    let EntityType::Extended(extended) = entity else {
        return None;
    };
    let frame_points = crate::entities::extended::point_cloud_frame_lines(extended)?;
    let rendered = convert(entity, document)?;
    let RenderObject::Lines(body_points) = rendered.object else {
        return None;
    };
    // A cloud whose scan file is found draws its points instead of its
    // extents box; the box stays behind, unseen, to pick the cloud, with its
    // faces so a click among the points selects it too.
    let mut shown = true;
    let (mut pick_tris, mut pick_tris_low) = (Vec::new(), Vec::new());
    if let document::entities::ExtendedEntityData::PointCloudEx(data) = &extended.data {
        // Its box shows too with every point hidden (the reference does),
        // and always with POINTCLOUDBOUNDARY 2 (measured: 1, the default,
        // shows no box, selected or not).
        let pc = crate::scene::model::point_cloud::setting("POINTCLOUDBOUNDARY");
        let always = pc.is_some_and(|s| crate::scene::model::point_cloud::setting_value(document, s) == 2);
        shown = always || crate::scene::model::point_cloud::shows_no_points(document, data);
        let c = document::entities::point_cloud_ex_corners(data).map(|c| [c.x, c.y, c.z]);
        let mut tris = Vec::with_capacity(36);
        for [a, b, d, e] in [
            [0, 1, 3, 2],
            [4, 5, 7, 6],
            [0, 1, 4, 5],
            [2, 3, 6, 7],
            [0, 2, 4, 6],
            [1, 3, 5, 7],
        ] {
            tris.extend([c[a], c[b], c[e], c[a], c[e], c[d]]);
        }
        (pick_tris, pick_tris_low) = points_to_ds(tris);
    }
    let (points, points_low) = points_to_ds(body_points);
    let mut wires = vec![WireModel {
        display_visible: shown,
        plot_visible: shown,
        name: crate::display::wire_model::WireName::from_handle(handle),
        color,
        selected,
        line_weight_px,
        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
            points: points.into(),
            points_low: points_low.into(),
            key_vertices: rendered.key_vertices,
            extras: crate::display::wire_model::WireExtras {
                snap_pts: rendered.snap_pts,
                tangent_geoms: rendered.tangent_geoms,
                pick_tris,
                pick_tris_low,
                ..Default::default()
            }
            .into_optional(),
        }),
        ..Default::default()
    }];
    let mode = crate::scene::frame::mode(document, crate::scene::frame::FrameKind::PointCloudClip, crate::scene::frame::DEFAULT_PROFILE_IMAGE_FRAME);
    if !frame_points.is_empty() {
        let (points, points_low) = points_to_ds(frame_points);
        let mut frame = WireModel::solid_named(
            crate::display::wire_model::WireName::from_handle(handle),
            points,
            color,
            selected,
        );
        frame.points_low = points_low.into();
        frame.line_weight_px = line_weight_px;
        frame.display_visible = mode != 0;
        frame.plot_visible = mode == 1;
        wires.push(frame);
    }
    Some(wires)
}

/// Lift a WireModel built in a local frame (a fixed f64 origin subtracted) back
/// to absolute world coordinates, re-splitting every position — polyline points
/// and SDF glyph vertices — into double-single so it stays precise at UTM scale.
/// The MLINE complex-linetype path uses this because `apply_along` lays out its
/// dashes and glyphs in f32, which would otherwise quantise fine spacing far
/// from the origin.
pub fn shift_wire_to_world(w: &mut WireModel, origin: [f64; 3]) {
    if !w.points.is_empty() {
        let mut hi = Vec::with_capacity(w.points.len());
        let mut lo = Vec::with_capacity(w.points.len());
        for p in &w.points {
            if p[0].is_nan() {
                hi.push([f32::NAN; 3]);
                lo.push([0.0; 3]);
                continue;
            }
            let (h, l) = split_ds_xyz(
                p[0] as f64 + origin[0],
                p[1] as f64 + origin[1],
                p[2] as f64 + origin[2],
            );
            hi.push(h);
            lo.push(l);
        }
        w.points = hi.into();
        w.points_low = lo.into();
    }
    if !w.text_verts.is_empty() {
        for tv in &mut w.text_verts {
            let (h, l) = split_ds_xyz(
                tv.pos[0] as f64 + tv.pos_low[0] as f64 + origin[0],
                tv.pos[1] as f64 + tv.pos_low[1] as f64 + origin[1],
                tv.pos[2] as f64 + tv.pos_low[2] as f64 + origin[2],
            );
            tv.pos = h;
            tv.pos_low = l;
        }
    }
    if w.aabb != WireModel::UNBOUNDED_AABB {
        w.aabb = [
            w.aabb[0] + origin[0] as f32,
            w.aabb[1] + origin[1] as f32,
            w.aabb[2] + origin[0] as f32,
            w.aabb[3] + origin[1] as f32,
        ];
    }
}

// ── Public entry points ────────────────────────────────────────────────────

/// Tessellate one entity into a WireModel.
/// For Text/MText entities this produces one WireModel with all glyph strokes
/// encoded as NaN-separated segments (wire_gpu skips NaN pairs).
/// For Solid3D entities this returns an empty wire; mesh tessellation lives
/// in `solid3d_tess` and is uploaded via the mesh pipeline instead.
pub fn tessellate(
    document: &Document,
    handle: Handle,
    entity: &EntityType,
    selected: bool,
    entity_color: [f32; 4],
    pattern_length: f32,
    pattern: [f32; 8],
    line_weight_px: f32,
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    world_per_pixel: Option<f32>,
    // Canvas background colour — used for the MTEXT background *mask* fill
    // (flag 0x02, "use drawing window colour") so the mask erases geometry
    // behind the text the way a wipeout does.
    bg_color: [f32; 4],
    // When true, TEXT/MTEXT run-groups ALSO emit their glyph outline strokes as
    // polyline points (not just SDF quads). The in-app MTEXT editor preview
    // draws those strokes on a 2D canvas that can't run the SDF shader; every
    // other caller passes false and gets the normal SDF-only text.
    force_text_strokes: bool,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> Vec<WireModel> {
    // A paragraph in a plane of its own is laid out in its object coordinates,
    // where it lies level, about its insertion point, and is stood up there.
    if let EntityType::MText(text) = entity {
        if let Some((mut level, plane)) = crate::entities::mtext_plane::leveled(text) {
            level.insertion_point = document::types::Vector3::ZERO;
            let mut wires = tessellate(
                document,
                handle,
                &EntityType::MText(Box::new(level)),
                selected,
                entity_color,
                pattern_length,
                pattern,
                line_weight_px,
                anno_scale,
                annotation_scale_handle,
                world_per_pixel,
                bg_color,
                force_text_strokes,
                display_options,
            );
            let at = text.insertion_point;
            for wire in &mut wires {
                super::multileader_tess::stand_wire_up(wire, plane);
                super::multileader_tess::lift_wire_to_world(wire, [at.x, at.y, at.z]);
            }
            return wires;
        }
    }
    let mut wires = tessellate_wires(
        document,
        handle,
        entity,
        selected,
        entity_color,
        pattern_length,
        pattern,
        line_weight_px,
        anno_scale,
        annotation_scale_handle,
        world_per_pixel,
        bg_color,
        force_text_strokes,
        display_options,
    );
    // A path split over several wires has no one pattern to close.
    let mut drawn = wires.iter_mut().filter(|wire| !wire.points.is_empty());
    if let (Some(wire), None) = (drawn.next(), drawn.next()) {
        let points = wire.points.iter().enumerate().map(|(index, p)| {
            let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
            [
                p[0] as f64 + low[0] as f64,
                p[1] as f64 + low[1] as f64,
                p[2] as f64 + low[2] as f64,
            ]
        });
        let closure = dash_closure_of(entity, &wire.key_vertices, points);
        wire.dash_closure = closure;
    }
    wires
}

/// The wire of a plain point ([`crate::entities::point::is_plain`]), all but
/// its name and colours. Both the entity tessellation and the point table
/// ([`crate::scene::point_table`]) take a point's shape from here, so there is
/// one description of it.
pub fn plain_point_wire(
    location: [f64; 3],
    dot: bool,
    glyph: crate::entities::point::PointGlyph,
    line_weight_px: f32,
    world_per_pixel: Option<f32>,
) -> WireModel {
    let (render, marker) = crate::entities::point::plain_render(location, dot, glyph);
    let points = match render.object {
        RenderObject::Dot(position) => {
            return dot_wire_model(
                Default::default(),
                WireModel::WHITE,
                false,
                position,
                world_per_pixel,
            );
        }
        RenderObject::Lines(points) => points,
        _ => Vec::new(),
    };
    let (points, points_low) = points_to_ds(points);
    WireModel {
        point_marker: marker.map(Box::new),
        line_weight_px,
        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
            points: points.into(),
            points_low: points_low.into(),
            extras: crate::display::wire_model::WireExtras {
                snap_pts: render.snap_pts,
                ..Default::default()
            }
            .into_optional(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn dot_wire_model(
    name: crate::display::wire_model::WireName,
    color: [f32; 4],
    selected: bool,
    position: [f64; 3],
    world_per_pixel: Option<f32>,
) -> WireModel {
    let [x, y, z] = [position[0] as f32, position[1] as f32, position[2] as f32];
    let [xl, yl, zl] = [
        (position[0] - x as f64) as f32,
        (position[1] - y as f64) as f32,
        (position[2] - z as f64) as f32,
    ];
    let s = world_per_pixel.map(|w| (w * 0.05).max(1e-7)).unwrap_or(0.005);
    WireModel {
        name,
        color,
        selected,
        node_snap_from_dot: true,
        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
            points: vec![
                [x - s, y, z],
                [x + s, y, z],
                [f32::NAN; 3],
                [x, y - s, z],
                [x, y + s, z],
            ]
            .into(),
            points_low: crate::display::point_residuals::PointResiduals::uniform_dot([xl, yl, zl]),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn tessellate_wires(
    document: &Document,
    handle: Handle,
    entity: &EntityType,
    selected: bool,
    entity_color: [f32; 4],
    pattern_length: f32,
    pattern: [f32; 8],
    line_weight_px: f32,
    anno_scale: f32,
    annotation_scale_handle: Option<Handle>,
    world_per_pixel: Option<f32>,
    bg_color: [f32; 4],
    force_text_strokes: bool,
    display_options: crate::scene::cache::block_cache::DisplayOptions,
) -> Vec<WireModel> {
    if let EntityType::Ole2Frame(ole) = entity {
        if crate::entities::ole2frame::hidden(ole, display_options.ole_hide) {
            return Vec::new();
        }
    }
    let color = if selected {
        WireModel::SELECTED
    } else {
        entity_color
    };
    let name = crate::display::wire_model::WireName::from_handle(handle);
    if let EntityType::Point(pt) = entity {
        if crate::entities::point::is_plain(pt) {
            let mut wire = plain_point_wire(
                [pt.location.x, pt.location.y, pt.location.z],
                crate::entities::point::always_dot(pt),
                crate::entities::point::PointGlyph::of(document),
                line_weight_px,
                world_per_pixel,
            );
            wire.name = name;
            wire.color = color;
            wire.selected = selected;
            return vec![wire];
        }
        if let Some(position) = crate::entities::point::dot_location(pt, document) {
            return vec![dot_wire_model(name, color, selected, position, world_per_pixel)];
        }
    }

    // Determine the effective annotation scale for this entity.
    //
    // Only annotative entities are auto-scaled by the current annotation scale;
    // everything else is manually pre-scaled (old convention with $DIMSCALE and
    // oversized text). Annotative-ness is resolved centrally from the entity's
    // per-object context, legacy XDATA, or annotative style (see
    // `scene::annotative::is_annotative`) so the bake and the panel agree.
    let anno_scale = crate::scene::annotative::effective_annotation_scale_for(
        document,
        entity,
        anno_scale,
        annotation_scale_handle,
    );

    // An annotative MTEXT shown at another scale than its default one carries
    // that scale's frame (width, columns, extents) in model units, but it is
    // laid out at its stored (default) height and then scaled by `anno_scale`.
    // Bring the frame back to the stored height first, or it is scaled twice
    // and a 1:20 representation of a 1:50 text wraps at 0.4 × its width.
    let rescaled;
    let entity = match entity {
        EntityType::MText(m) if anno_scale > 1e-9 && (anno_scale - 1.0).abs() > 1e-6 => {
            let k = 1.0 / anno_scale as f64;
            let mut m = m.clone();
            m.rectangle_width *= k;
            m.rectangle_height = m.rectangle_height.map(|h| h * k);
            m.extents_width *= k;
            m.extents_height *= k;
            crate::entities::mtext_columns::scale_columns(&mut m.column_data, k);
            rescaled = EntityType::MText(m);
            &rescaled
        }
        _ => entity,
    };

    // Fill rendering and picking use the hatch model. Only add the clipped
    // pattern strokes to the snap geometry when the user opts in.
    if let EntityType::Hatch(hatch) = entity {
        if !display_options.hatch_osnap || hatch.is_solid || hatch.gradient_color.enabled {
            return Vec::new();
        }
        let Some(model) = crate::scene::Scene::hatch_model_from_dxf(hatch, color) else {
            return Vec::new();
        };
        // A snap looks at every stroke of a wire near the cursor, so a wire
        // holds a few neighbouring ones only.
        const STROKES_PER_WIRE: usize = 32;
        return model
            .pattern_strokes_in_space()
            .chunks(STROKES_PER_WIRE)
            .map(|strokes| {
                let mut points = Vec::with_capacity(strokes.len() * 3);
                for &[start, end] in strokes {
                    if !points.is_empty() {
                        points.push([f64::NAN; 3]);
                    }
                    points.extend([start, end]);
                }
                let mut wire = WireModel::solid_f64_named(name.clone(), points.clone(), color, false);
                wire.tangent_geoms = strokes
                    .iter()
                    .map(|ends| {
                        let [p1, p2] = ends.map(|end| end.map(|x| x as f32));
                        TangentGeom::Line { p1, p2 }
                    })
                    .collect();
                wire.key_vertices = points;
                wire.snap_only = true;
                wire.display_visible = false;
                wire.plot_visible = false;
                wire
            })
            .collect();
    }

    // MultiLeader is handled by scene/mod.rs since it emits multiple WireModels
    // (leader, text, frame, fill) with distinct colors.
    if let EntityType::Leader(leader) = entity {
        return leader.tessellate(
            document,
            handle,
            selected,
            entity_color,
            line_weight_px,
            anno_scale,
        );
    }

    // MLINE emits one WireModel per style element so each parallel line keeps
    // its own colour and linetype — a red Continuous line under a yellow dashed
    // line reads as the two-tone multiline the style defines. Handled here, like
    // Leader, because the single-colour the kernel `Lines` path can't carry
    // per-element colour.
    if let EntityType::MLine(m) = entity {
        let lines = crate::entities::mline::mline_lines(m, document);
        if lines.is_empty() {
            return vec![];
        }
        let snap_pts: Vec<(glam::DVec3, SnapHint)> = m
            .vertices
            .iter()
            .map(|v| {
                (
                    glam::DVec3::new(v.position.x, v.position.y, v.position.z),
                    SnapHint::Node,
                )
            })
            .collect();
        let key_vertices: Vec<[f64; 3]> = m
            .vertices
            .iter()
            .map(|v| [v.position.x, v.position.y, v.position.z])
            .collect();

        let mut out: Vec<WireModel> = Vec::with_capacity(lines.len());
        if let Some(style) = crate::entities::mline::resolved_mline_style(m, document) {
            let triangles = crate::entities::mline::mline_fill_triangles_with_style(m, style);
            if !triangles.is_empty() {
                let (fill_tris, fill_tris_low) = points_to_ds(triangles);
                let fill_color = if selected {
                    WireModel::SELECTED
                } else {
                    match style.fill_color {
                        AcadColor::ByLayer | AcadColor::ByBlock => entity_color,
                        other => {
                            let [r, g, b, _] =
                                crate::display::tess_util::aci_to_rgba(&other);
                            [r, g, b, entity_color[3]]
                        }
                    }
                };
                out.push(WireModel {
                    fill_is_2d_solid: true,
                    name: name.clone(),
                    color: fill_color,
                    selected,
                    line_weight_px,
                    geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                        extras: crate::display::wire_model::WireExtras {
                            fill_tris,
                            fill_tris_low,
                            ..Default::default()
                        }
                        .into_optional(),
                        ..Default::default()
                    }),
                    ..Default::default()
                });
            }
        }
        let mut snap_attached = false;
        for l in lines {
            if l.points.is_empty() {
                continue;
            }
            // Each element draws as the line EXPLODE makes of it: its colour
            // and linetype resolved like any entity's, ByLayer through the
            // multiline's layer, ByBlock as a ByBlock entity's. A complex
            // element is walked where its scale and path on the sheet are known
            // (`walk_mline_element`, `emit_complex_walk`), which reads the
            // element's linetype off the wire; each aligns on its own length.
            // The viewport and block context re-resolve both off the wire.
            // Selection forces a plain solid highlight.
            let (element_color, element_pattern_length, element_pattern, aci) =
                crate::scene::mline_style::element_style(document, m, l.color, &l.linetype, None);
            let wcolor = if selected {
                WireModel::SELECTED
            } else {
                element_color
            };
            let (pattern_length, pattern) = if selected {
                (0.0, [0.0; 8])
            } else {
                (element_pattern_length, element_pattern)
            };
            let mut elem_wires: Vec<WireModel> = Vec::new();
            {
                let element_linetype = Some(l.linetype.clone());
                let (pts, pts_low) = points_to_ds(l.points);
                elem_wires.push(WireModel {
                    name: name.clone(),
                    color: wcolor,
                    selected,
                    line_weight_px,
                    aci,
                    plinegen: false,
                    style: crate::display::wire_model::WireStyle {
                        pattern_length,
                        pattern,
                        ..Default::default()
                    }
                    .into_optional(),
                    geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                        points: pts.into(),
                        points_low: pts_low.into(),
                        extras: crate::display::wire_model::WireExtras {
                            element_linetype,
                            element_color: Some(l.color),
                            ..Default::default()
                        }
                        .into_optional(),
                        ..Default::default()
                    }),
                    ..Default::default()
                });
            }

            // Snap / key vertices ride the first emitted wire only (they describe
            // the whole entity, not one element).
            if !snap_attached {
                if let Some(w0) = elem_wires.first_mut() {
                    w0.set_snap_pts(snap_pts.clone());
                    w0.key_vertices = key_vertices.clone();
                    snap_attached = true;
                }
            }
            out.append(&mut elem_wires);
        }
        if out.is_empty() {
            return vec![];
        }
        return out;
    }

    if let Some(wires) =
        point_cloud_wires(document, handle, entity, selected, color, line_weight_px)
    {
        return wires;
    }

    // ── Try the kernel path first ───────────────────────────────────────────
    // Zoom-adaptive circles scale their segment count from the current zoom level and radius.
    // Relative-PDSIZE points size their glyph from the current zoom so they
    // stay a roughly constant on-screen size; otherwise the header-driven path.
    let mut covered = Vec::new();
    let mut convert_entity = || {
        crate::entities::circle::relative_render(entity, document, world_per_pixel)
            .or_else(|| crate::entities::point::relative_render(entity, document, world_per_pixel))
            .or_else(|| crate::entities::light::relative_render(entity, document, world_per_pixel))
            .or_else(|| match entity {
                EntityType::Text(text) => Some(crate::entities::text::to_render_at_scale(
                    text, document, anno_scale,
                )),
                EntityType::MText(text) => {
                    let (drawn, background) =
                        crate::entities::mtext::to_render_with_background(text, document);
                    covered = background;
                    Some(drawn)
                }
                _ => convert(entity, document),
            })
    };
    // A dashed curve is drawn from its points at every zoom, not by the GPU's
    // exact circles and arcs, so the zoom-independent set samples it finely.
    let te = if world_per_pixel.is_none() && pattern_length > 0.0 {
        crate::entities::curve::with_fine_curves(convert_entity)
    } else {
        convert_entity()
    };
    if let Some(mut te) = te {
        if let Some(center) = geometric_center(entity) {
            te.snap_pts.push((center, SnapHint::GeometricCenter));
        }
        match te.object {
            // ── Text / MText: pre-tessellated glyph strokes ───────────────
            //
            // Strokes are pre-grouped by world origin (one TextStroke per
            // line / per run / per fragment), each carrying an optional
            // colour override produced by MTEXT inline `\C` / `\c`. We bin
            // groups by override colour and emit one WireModel per bin so a
            // single MTEXT can hand back N colour-distinct wires when the
            // value mixes inline colours.
            RenderObject::Text(stroke_groups) => {
                let entity_zf = entity_z(entity) as f64;
                let elev_v = entity_zf;

                // Scale MTEXT around its attachment point.
                let ref_origin = match entity {
                    EntityType::MText(m) => [m.insertion_point.x, m.insertion_point.y],
                    _ => stroke_groups
                        .first()
                        .map(|g| g.origin)
                        .unwrap_or([0.0, 0.0]),
                };

                let ref_lx_v = ref_origin[0];
                let ref_ly_v = ref_origin[1];

                // Selection forces a single uniform colour — never split.
                let split_by_color = !selected;

                // Bins: key = (Some(rgb), bold, filled). Bold strokes bin
                // separately so the editor preview can draw them with a wider
                // pen; filled (TrueType) glyphs bin apart from pen strokes so
                // their outlines skip the entity lineweight (#4111).
                struct TextBin {
                    color: Option<[f32; 3]>,
                    by_layer: bool,
                    bold: bool,
                    filled: bool,
                    pts: Vec<[f32; 3]>,
                    pts_low: Vec<[f32; 3]>,
                    fill_tris: Vec<[f32; 3]>,
                    fill_tris_low: Vec<[f32; 3]>,
                }
                let mut bins: Vec<TextBin> = Vec::new();
                let mut bin_first: Vec<bool> = Vec::new();
                let find_or_make = |key: Option<[f32; 3]>,
                                    by_layer: bool,
                                    bold: bool,
                                    filled: bool,
                                    bins: &mut Vec<TextBin>,
                                    firsts: &mut Vec<bool>|
                 -> usize {
                    if let Some(i) = bins
                        .iter()
                        .position(|b| {
                            b.color == key
                                && b.by_layer == by_layer
                                && b.bold == bold
                                && b.filled == filled
                        })
                    {
                        i
                    } else {
                        bins.push(TextBin {
                            color: key,
                            by_layer,
                            bold,
                            filled,
                            pts: Vec::new(),
                            pts_low: Vec::new(),
                            fill_tris: Vec::new(),
                            fill_tris_low: Vec::new(),
                        });
                        firsts.push(true);
                        bins.len() - 1
                    }
                };

                let anno = anno_scale as f64;
                // Run groups normally render as textured quads. Web runs that
                // require bidi or joined-script shaping keep their already
                // shaped vector geometry because the per-glyph SDF path has no
                // cluster-position data.
                for group in stroke_groups.iter().filter(|group| {
                    force_text_strokes
                        || group.run().is_none()
                        || group.run().is_some_and(|run| {
                            crate::text::web_font::requires_shaping(&run.text)
                        })
                }) {
                    let lx_v = group.origin[0];
                    let ly_v = group.origin[1];
                    let slx_v = (lx_v - ref_lx_v) * anno + ref_lx_v;
                    let sly_v = (ly_v - ref_ly_v) * anno + ref_ly_v;
                    let (strokes, fill_tris) = group.outlines();
                    let bin_key = if split_by_color { group.color } else { None };
                    let bin_by_layer = split_by_color && group.by_layer;
                    let group_bold = group.run().is_some_and(|r| r.bold);
                    let bi = find_or_make(
                        bin_key,
                        bin_by_layer,
                        group_bold,
                        !fill_tris.is_empty(),
                        &mut bins,
                        &mut bin_first,
                    );

                    // 1. Process outline strokes
                    for stroke in strokes.iter() {
                        if stroke.len() < 2 {
                            continue;
                        }
                        if !bin_first[bi] && !bins[bi].pts.is_empty() {
                            bins[bi].pts.push([f32::NAN, f32::NAN, f32::NAN]);
                            bins[bi].pts_low.push([0.0; 3]);
                        }
                        bin_first[bi] = false;
                        for &[x, y] in stroke {
                            let world = if let Some(plane) = group.plane {
                                let scaled_origin = [
                                    plane.scale_origin[0]
                                        + (plane.origin[0] - plane.scale_origin[0]) * anno,
                                    plane.scale_origin[1]
                                        + (plane.origin[1] - plane.scale_origin[1]) * anno,
                                    plane.scale_origin[2]
                                        + (plane.origin[2] - plane.scale_origin[2]) * anno,
                                ];
                                let x = x as f64 * anno;
                                let y = y as f64 * anno;
                                [
                                    scaled_origin[0] + plane.x_axis[0] * x + plane.y_axis[0] * y,
                                    scaled_origin[1] + plane.x_axis[1] * x + plane.y_axis[1] * y,
                                    scaled_origin[2] + plane.x_axis[2] * x + plane.y_axis[2] * y,
                                ]
                            } else {
                                [x as f64 * anno + slx_v, y as f64 * anno + sly_v, elev_v]
                            };
                            let (h, l) = split_ds_xyz(world[0], world[1], world[2]);
                            bins[bi].pts.push(h);
                            bins[bi].pts_low.push(l);
                        }
                    }

                    // 2. Process fill triangles
                    for &[x, y] in fill_tris.iter() {
                        let world = if let Some(plane) = group.plane {
                            let scaled_origin = [
                                plane.scale_origin[0]
                                    + (plane.origin[0] - plane.scale_origin[0]) * anno,
                                plane.scale_origin[1]
                                    + (plane.origin[1] - plane.scale_origin[1]) * anno,
                                plane.scale_origin[2]
                                    + (plane.origin[2] - plane.scale_origin[2]) * anno,
                            ];
                            let x = x as f64 * anno;
                            let y = y as f64 * anno;
                            [
                                scaled_origin[0] + plane.x_axis[0] * x + plane.y_axis[0] * y,
                                scaled_origin[1] + plane.x_axis[1] * x + plane.y_axis[1] * y,
                                scaled_origin[2] + plane.x_axis[2] * x + plane.y_axis[2] * y,
                            ]
                        } else {
                            [x as f64 * anno + slx_v, y as f64 * anno + sly_v, elev_v]
                        };
                        let (h, l) = split_ds_xyz(world[0], world[1], world[2]);
                        bins[bi].fill_tris.push(h);
                        bins[bi].fill_tris_low.push(l);
                    }
                }

                // ── SDF glyph quads ──────────────────────────────────────
                // Build each run's glyph quads here and carry them on the wire.
                // They ride with the wire through the tess memo, hit-
                // materialisation and (for block content) the block-expand
                // transform — no separate document-wide collector.
                let mut sdf_verts: Vec<crate::display::text_vertex::TextVertex> = Vec::new();
                let mut sdf_by_layer: Vec<std::ops::Range<usize>> = Vec::new();
                let mut searchable: Vec<crate::display::wire_model::SearchableTextRun> =
                    Vec::new();
                {
                    {
                        use crate::display::wire_model::clean_searchable_text;
                        use crate::display::wire_model::SearchableTextRun;
                        // Selection tints the whole run; otherwise inline `\C`
                        // colours (bin key) win, falling back to entity colour.
                        for group in &stroke_groups {
                            let Some(run) = group.run() else { continue };
                            if crate::text::web_font::requires_shaping(&run.text) {
                                continue;
                            }
                            // Searchable counterpart, cleaned once here and
                            // pushed after layout below (one run per laid-out
                            // group, so MTEXT wrap/attachment and rotation are
                            // already baked into the origin — no re-layout).
                            let visible = clean_searchable_text(&run.text);
                            let slx_v = (group.origin[0] - ref_lx_v) * anno + ref_lx_v;
                            let sly_v = (group.origin[1] - ref_ly_v) * anno + ref_ly_v;
                            // Base colour only (inline `\C` wins). Selection /
                            // hover recolouring is done by the text-highlight
                            // overlay, so the base glyphs stay neutral — else a
                            // deselect would leave stale-tinted glyphs until the
                            // next geometry rebuild (the base text buffer only
                            // rebuilds on geometry, not on a pick).
                            let gcolor = group
                                .color
                                .map(|c| [c[0], c[1], c[2], entity_color[3]])
                                .unwrap_or(entity_color);
                            let gcolor = crate::scene::view::render::adapt_to_bg(
                                gcolor,
                                text_contrast_background(entity, bg_color),
                            );
                            let (quads, pen_adv) =
                                crate::text::glyph_quads::layout_glyph_quads_shared(
                                    run.height,
                                    run.rotation,
                                    run.width_factor,
                                    run.oblique,
                                    run.tracking,
                                    &run.font,
                                    run.bold,
                                    &run.text,
                                );
                            let first_vertex = sdf_verts.len();
                            if let Some(plane) = group.plane {
                                let scaled_origin = [
                                    plane.scale_origin[0]
                                        + (plane.origin[0] - plane.scale_origin[0]) * anno,
                                    plane.scale_origin[1]
                                        + (plane.origin[1] - plane.scale_origin[1]) * anno,
                                    plane.scale_origin[2]
                                        + (plane.origin[2] - plane.scale_origin[2]) * anno,
                                ];
                                crate::scene::pipeline::text_gpu::push_glyph_vertices_on_plane(
                                    &mut sdf_verts,
                                    &quads,
                                    scaled_origin,
                                    plane.x_axis,
                                    plane.y_axis,
                                    anno,
                                    gcolor,
                                    0.0,
                                );
                            } else {
                                crate::display::text_vertex::push_glyph_vertices(
                                    &mut sdf_verts,
                                    &quads,
                                    [slx_v, sly_v, elev_v],
                                    anno,
                                    gcolor,
                                    0.0,
                                );
                            }
                            if group.by_layer && sdf_verts.len() > first_vertex {
                                sdf_by_layer.push(first_vertex..sdf_verts.len());
                            }
                            // Searchable run: same adapted colour as the quads,
                            // exact pen advance in world units (layout's final
                            // pen position × annotation factor, like the quads).
                            if !visible.is_empty() {
                                let advance = crate::text::glyph_quads::written_advance(run, &visible, pen_adv);
                                let mut written = SearchableTextRun {
                                    text: visible,
                                    height: (f64::from(run.height) * anno) as f32,
                                    rotation: run.rotation,
                                    color: gcolor,
                                    bold: run.bold,
                                    font: run.font.clone(),
                                    adv_width: (f64::from(advance) * anno) as f32,
                                    shear: run.oblique.tan(),
                                    ..Default::default()
                                };
                                match group.plane {
                                    // Laid out about the plane's origin, then
                                    // stood where the plane is.
                                    Some(plane) => {
                                        let at = |i: usize| {
                                            plane.scale_origin[i]
                                                + (plane.origin[i] - plane.scale_origin[i]) * anno
                                        };
                                        let origin = [at(0), at(1), at(2)];
                                        crate::display::wire_model::map_searchable_runs(
                                            std::slice::from_mut(&mut written),
                                            &|p| {
                                                std::array::from_fn(|i| {
                                                    origin[i] + plane.x_axis[i] * p[0] + plane.y_axis[i] * p[1]
                                                })
                                            },
                                        );
                                    }
                                    None => written.origin = [slx_v, sly_v, elev_v],
                                }
                                searchable.push(written);
                            }
                        }
                    }
                }

                let snap_pts = te.snap_pts;
                let key_vertices: Vec<[f64; 3]> = te.key_vertices.into_iter().collect();

                // Derive the pick box from the rendered glyph quads.
                let text_aabb = if !sdf_verts.is_empty() {
                    let (mut nx, mut ny, mut xx, mut xy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                    for v in &sdf_verts {
                        let x = v.pos[0] as f64 + v.pos_low[0] as f64;
                        let y = v.pos[1] as f64 + v.pos_low[1] as f64;
                        nx = nx.min(x);
                        xx = xx.max(x);
                        ny = ny.min(y);
                        xy = xy.max(y);
                    }
                    [nx as f32, ny as f32, xx as f32, xy as f32]
                } else {
                    WireModel::UNBOUNDED_AABB
                };

                // FIELDDISPLAY: a field shows on a gray box behind its glyphs,
                // on screen only — for SDF glyphs and shaped stroke text alike.
                let mut field_background: Option<WireModel> = None;
                if display_options.field_display
                    && crate::entities::field::hosts_field(document, entity)
                {
                    let runs =
                        field_run_corner_groups(document, entity, &stroke_groups, anno, ref_origin);
                    let corner_groups = match entity {
                        _ if runs.is_some() => runs.unwrap_or_default(),
                        _ if text_aabb == WireModel::UNBOUNDED_AABB => Vec::new(),
                        EntityType::MText(m) => {
                            let rotation = stroke_groups
                                .iter()
                                .find_map(|group| group.run().map(|run| run.rotation as f64))
                                .unwrap_or(m.rotation);
                            let drawn = crate::entities::mtext::with_drawn_columns(m, document);
                            oriented_mtext_corner_groups(
                                &sdf_verts,
                                drawn.as_ref().unwrap_or(m),
                                rotation,
                                0.0,
                                anno,
                            )
                        }
                        EntityType::Text(t) => vec![oriented_text_corners(
                            &sdf_verts,
                            [t.insertion_point.x, t.insertion_point.y],
                            t.rotation,
                            0.0,
                        )],
                        EntityType::AttributeEntity(a) => vec![oriented_text_corners(
                            &sdf_verts,
                            [a.insertion_point.x, a.insertion_point.y],
                            a.rotation,
                            0.0,
                        )],
                        _ => Vec::new(),
                    };
                    let mut ft = Vec::with_capacity(6 * corner_groups.len());
                    let mut ftl = Vec::with_capacity(6 * corner_groups.len());
                    for corners in &corner_groups {
                        for &k in &[0usize, 1, 2, 0, 2, 3] {
                            let (h, lo) = split_ds_xyz(corners[k][0], corners[k][1], elev_v);
                            ft.push(h);
                            ftl.push(lo);
                        }
                    }
                    if !ft.is_empty() {
                        field_background = Some(WireModel {
                            plot_visible: false,
                            name: name.clone(),
                            color: crate::entities::field::BACKGROUND,
                            selected,
                            line_weight_px,
                            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                                extras: crate::display::wire_model::WireExtras {
                                    fill_tris: ft,
                                    fill_tris_low: ftl,
                                    ..Default::default()
                                }
                                .into_optional(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        });
                    }
                }
                // Built for both branches below: text with run-less strokes
                // (underline, a fraction rule) takes the stroke route, and its
                // mask and frame must not be lost there.
                let mtext_chrome = || {
                    let mut wires: Vec<WireModel> = Vec::new();
                    // MTEXT background mask and frame follow the box of the text.
                    if text_aabb != WireModel::UNBOUNDED_AABB {
                        if let EntityType::MText(m) = entity {
                            // Bit 0 turns the fill on; bit 1 only says that
                            // it takes the window's colour, and a text keeps
                            // that choice with its mask turned off (2).
                            let has_fill = m.background_fill_flags & 0x01 != 0;
                            let has_frame = m.background_fill_flags & 0x10 != 0;
                            if has_fill || has_frame {
                                let text_rotation = stroke_groups
                                    .iter()
                                    .find_map(|group| {
                                        group.run().map(|run| run.rotation as f64)
                                    })
                                    .unwrap_or(m.rotation);
                                let text_height = m.height * anno;
                                let scale = if has_fill {
                                    m.background_scale
                                } else {
                                    FRAME_SCALE
                                };
                                let pad = (scale - 1.0).max(0.0) * text_height;
                                let corner_groups = mtext_background_corners(
                                    m,
                                    &covered,
                                    text_rotation,
                                    pad,
                                    anno,
                                );
                                // Fill / mask — two triangles behind the glyphs.
                                if has_fill {
                                    let mut fill_color = if m.background_fill_flags & 0x02 != 0 {
                                        bg_color
                                    } else {
                                        color_or_inherit(&m.background_color, bg_color)
                                    };
                                    // Group 441: the mask's own transparency,
                                    // as a leader's background fill does.
                                    fill_color[3] *=
                                        mtext_background_opacity(m.background_transparency);
                                    let mut ft = Vec::with_capacity(6 * corner_groups.len());
                                    let mut ftl = Vec::with_capacity(6 * corner_groups.len());
                                    for corners in &corner_groups {
                                        for &k in &[0usize, 1, 2, 0, 2, 3] {
                                            let (h, lo) =
                                                split_ds_xyz(corners[k][0], corners[k][1], elev_v);
                                            ft.push(h);
                                            ftl.push(lo);
                                        }
                                    }
                                    wires.push(WireModel {
                                        bg_adapt: (m.background_fill_flags & 0x02 != 0).then(|| {
                                            Box::new(crate::display::wire_model::BgAdaptInputs {
                                                raw_color: fill_color,
                                                canvas_color: true,
                                                preserve_color: true,
                                                ..Default::default()
                                            })
                                        }),
                                        name: name.clone(),
                                        color: fill_color,
                                        selected,
                                        line_weight_px,
                                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                                            extras: crate::display::wire_model::WireExtras {
                                                fill_tris: ft,
                                                fill_tris_low: ftl,
                                                ..Default::default()
                                            }
                                            .into_optional(),
                                            ..Default::default()
                                        }),
                                        ..Default::default()
                                    });
                                }
                                // Text frame — a closed rectangle in the text
                                // colour around the same box.
                                if has_frame {
                                    let mut fp = Vec::with_capacity(6 * corner_groups.len());
                                    let mut fpl = Vec::with_capacity(6 * corner_groups.len());
                                    for (group_index, corners) in corner_groups.iter().enumerate() {
                                        if group_index > 0 {
                                            fp.push([f32::NAN; 3]);
                                            fpl.push([0.0; 3]);
                                        }
                                        for &[x, y] in &[
                                            corners[0], corners[1], corners[2], corners[3],
                                            corners[0],
                                        ] {
                                            let (h, lo) = split_ds_xyz(x, y, elev_v);
                                            fp.push(h);
                                            fpl.push(lo);
                                        }
                                    }
                                    wires.push(WireModel {
                                        name: name.clone(),
                                        color: entity_color,
                                        selected,
                                        line_weight_px,
                                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                                            points: fp.into(),
                                            points_low: fpl.into(),
                                            ..Default::default()
                                        }),
                                        ..Default::default()
                                    });
                                }
                            }
                        }
                    }
                    wires
                };
                // Empty input (no glyphs) → emit a single empty wire so the
                // entity still has a hit-test target via snap_pts. With SDF on
                // this is the normal path (strokes suppressed) and the wire
                // also carries the glyph quads built above.
                if bins.is_empty() {
                    let mut wires: Vec<WireModel> = Vec::new();
                    wires.extend(field_background.take());
                    wires.extend(mtext_chrome());
                    // Debug (env OCS_TEXT_BOX): draw a rectangle around the glyph
                    // bounds as a separate outline wire so the text box is
                    // visible for testing. The empty text wire below is left
                    // untouched (still the SDF + pick target).
                    if !sdf_verts.is_empty() && crate::text::sdf_atlas::text_box_debug() {
                        let [nx, ny, xx, xy] = text_aabb;
                        let (nx, ny, xx, xy) = (nx as f64, ny as f64, xx as f64, xy as f64);
                        let mut pts = Vec::with_capacity(5);
                        let mut low = Vec::with_capacity(5);
                        for (x, y) in [(nx, ny), (xx, ny), (xx, xy), (nx, xy), (nx, ny)] {
                            let (hh, ll) = split_ds_xyz(x, y, elev_v);
                            pts.push(hh);
                            low.push(ll);
                        }
                        wires.push(WireModel {
                            name: name.clone(),
                            color: [1.0, 0.0, 1.0, 1.0],
                            selected,
                            line_weight_px,
                            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                                points: pts.into(),
                                points_low: low.into(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        });
                    }
                    wires.push(WireModel {
                        // Glyphs adapted against the text's own fill colour
                        // keep it under any background: say so, or the view
                        // would swap them against the canvas.
                        bg_adapt: explicit_mtext_background(entity).map(|fill| {
                            Box::new(crate::display::wire_model::BgAdaptInputs {
                                raw_color: color,
                                contrast_bg: Some(fill),
                                ..Default::default()
                            })
                        }),
                        name,
                        color,
                        selected,
                        line_weight_px,
                        aabb: text_aabb,
                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                            key_vertices,
                            extras: crate::display::wire_model::WireExtras {
                                snap_pts,
                                tangent_geoms: te.tangent_geoms,
                                text_verts: sdf_verts,
                                text_by_layer: sdf_by_layer,
                                searchable_text: searchable,
                                ..Default::default()
                            }
                            .into_optional(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    });
                    return wires;
                }

                let mut out: Vec<WireModel> = Vec::new();
                out.extend(field_background);
                out.extend(mtext_chrome());
                let mut is_first = true;
                for bin in bins {
                    let wire_color = match bin.color {
                        Some([r, g, b]) => [r, g, b, color[3]],
                        None => color,
                    };
                    // Bold text strokes carry a wider pen so the editor preview
                    // draws them thicker (these stroke wires exist only when
                    // strokes are forced, i.e. the preview; the main render uses
                    // SDF where bold is a wider baked pen).
                    // A filled glyph's outline only smooths the fill's edge;
                    // TrueType text takes no lineweight, so it stays a hairline.
                    let bin_lw = if bin.filled {
                        0.0
                    } else if bin.bold {
                        line_weight_px.max(1.0) * 2.4
                    } else {
                        line_weight_px
                    };

                    if !bin.pts.is_empty() {
                        let (snap, keys, tangents) = if is_first {
                            is_first = false;
                            (
                                snap_pts.clone(),
                                key_vertices.clone(),
                                te.tangent_geoms.clone(),
                            )
                        } else {
                            (Vec::new(), Vec::new(), Vec::new())
                        };
                        out.push(WireModel {
                            name: name.clone(),
                            color: wire_color,
                            selected,
                            line_weight_px: bin_lw,
                            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                                points: bin.pts.into(),
                                points_low: bin.pts_low.into(),
                                key_vertices: keys,
                                extras: crate::display::wire_model::WireExtras {
                                    snap_pts: snap,
                                    tangent_geoms: tangents,
                                    strokes_by_layer: bin.by_layer,
                                    ..Default::default()
                                }
                                .into_optional(),
                            }),
                            ..Default::default()
                        });
                    }

                    if !bin.fill_tris.is_empty() {
                        let (snap, keys, tangents) = if is_first {
                            is_first = false;
                            (
                                snap_pts.clone(),
                                key_vertices.clone(),
                                te.tangent_geoms.clone(),
                            )
                        } else {
                            (Vec::new(), Vec::new(), Vec::new())
                        };
                        out.push(WireModel {
                            name: name.clone(),
                            color: wire_color,
                            selected,
                            line_weight_px,
                            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                                key_vertices: keys,
                                extras: crate::display::wire_model::WireExtras {
                                    snap_pts: snap,
                                    tangent_geoms: tangents,
                                    strokes_by_layer: bin.by_layer,
                                    fill_tris: bin.fill_tris,
                                    fill_tris_low: bin.fill_tris_low,
                                    ..Default::default()
                                }
                                .into_optional(),
                                ..Default::default()
                            }),
                            ..Default::default()
                        });
                    }
                }

                // Composite Text objects (e.g. a tolerance frame) keep geometry
                // in `bins` (run-less groups) and text in `sdf_verts` (run
                // groups). Emit the glyphs on their own wire carrying the tight
                // glyph-box AABB so the text draws + picks alongside the box
                // strokes. TEXT / MTEXT never reach here with SDF on (their bins
                // are empty → the early-return path above).
                if !sdf_verts.is_empty() {
                    out.push(WireModel {
                        name: name.clone(),
                        color,
                        selected,
                        line_weight_px,
                        aabb: text_aabb,
                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                            extras: crate::display::wire_model::WireExtras {
                                text_verts: sdf_verts,
                                text_by_layer: sdf_by_layer,
                                searchable_text: searchable,
                                ..Default::default()
                            }
                            .into_optional(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    });
                }

                if out.is_empty() {
                    out.push(WireModel {
                        name,
                        color,
                        selected,
                        line_weight_px,
                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                            key_vertices,
                            extras: crate::display::wire_model::WireExtras {
                                snap_pts,
                                tangent_geoms: te.tangent_geoms,
                                ..Default::default()
                            }
                            .into_optional(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    });
                }
                return out;
            }

            // ── Standard topology objects ─────────────────────────────────
            RenderObject::Dot(position) => {
                let key_vertices = te.key_vertices;
                if key_vertices.is_empty()
                    && te.tangent_geoms.is_empty()
                    && matches!(te.snap_pts.as_slice(), [(_, SnapHint::Node)])
                {
                    return vec![dot_wire_model(
                        name,
                        color,
                        selected,
                        position,
                        world_per_pixel,
                    )];
                }
                let [x, y, z] = [position[0] as f32, position[1] as f32, position[2] as f32];
                let [xl, yl, zl] = [
                    (position[0] - x as f64) as f32,
                    (position[1] - y as f64) as f32,
                    (position[2] - z as f64) as f32,
                ];
                let s = world_per_pixel.map(|w| (w * 0.05).max(1e-7)).unwrap_or(0.005);
                return vec![WireModel {
                    name,
                    color,
                    selected,
                    geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                        points: vec![
                            [x - s, y, z],
                            [x + s, y, z],
                            [f32::NAN; 3],
                            [x, y - s, z],
                            [x, y + s, z],
                        ]
                        .into(),
                        points_low: crate::display::point_residuals::PointResiduals::uniform_dot([
                            xl, yl, zl,
                        ]),
                        key_vertices,
                        extras: crate::display::wire_model::WireExtras {
                            snap_pts: te.snap_pts,
                            tangent_geoms: te.tangent_geoms,
                            ..Default::default()
                        }
                        .into_optional(),
                    }),
                    ..Default::default()
                }];
            }

            RenderObject::Lines(points) => {
                let (points, vertex_runs) =
                    polyline3d_dash_runs(entity, points, pattern_length, &display_options);
                // Points are world-space f64 from entity converters (polyline,
                // leader, mesh, solid2d, etc.). Subtract world_offset in f64
                // and split into double-single (high, low) f32 buffers — the
                // GPU shader pairs them so drawings at large UTM-style
                // coordinates keep sub-unit precision in the wire model and
                // don't jitter on camera movement.
                let (local_pts, local_pts_low) = points_to_ds(points);
                let snap_pts = te.snap_pts;
                let key_vertices: Vec<[f64; 3]> = te.key_vertices.into_iter().collect();
                let (fill_tris, fill_tris_low) = points_to_ds(te.fill_tris);
                // Only a real 3-D mesh surface (PolyfaceMesh / PolygonMesh /
                // the modern subdivision Mesh) fill renders shaded-only with
                // hidden-surface depth; every other `fill_tris` here (a SOLID's
                // filled quad — e.g. a `_BoxFilled` arrowhead) is a flat 2-D
                // overlay visible in every view mode. Leaving `Mesh` out drops
                // its face fill into the 2-D buffer, so it drew in wireframe too.
                let fill_is_3d = matches!(
                    entity,
                    EntityType::Face3D(_)
                        | EntityType::PolyfaceMesh(_)
                        | EntityType::PolygonMesh(_)
                        | EntityType::Mesh(_)
                ) || matches!(entity, EntityType::Solid(solid) if solid.thickness.abs() > 1.0e-10);
                // Thickness walls ride on the wire that carries their edges, not
                // on a wire of their own: they are pick geometry for that entity,
                // and `fill_tris` below deliberately splits off into a fill-only
                // wire (`is_fill_only`) which has no `points` to hang them from.
                let (pick_tris, pick_tris_low) = points_to_ds(te.pick_tris);
                let mut out = Vec::new();
                let mut is_first = true;

                // The perimeter of a flat filled SOLID only frames the fill:
                // it takes no lineweight, which would blunt an arrowhead's tip.
                let edge_weight_px = if matches!(entity, EntityType::Solid(_))
                    && !fill_is_3d
                    && !fill_tris.is_empty()
                {
                    0.0
                } else {
                    line_weight_px
                };

                // A thickened wide polyline's extrusion — its corner / cap
                // edges frame the solid tube and read black (like
                // solid-with-edges outlines), while the tube fill keeps the
                // entity colour. A thickened polyline without width has no
                // fill, so its edges are all there is and keep the entity
                // colour.
                let is_thick_extrusion = matches!(
                    entity,
                    EntityType::LwPolyline(p) if p.thickness.abs() > 1e-10
                ) || matches!(
                    entity,
                    EntityType::Polyline2D(p) if p.thickness.abs() > 1e-10
                );
                let edge_color = if is_thick_extrusion && polyline_max_width(entity) > 1e-9 {
                    [0.0, 0.0, 0.0, 1.0]
                } else {
                    color
                };
                // Basic curves keep their resolved linetype.
                let (edge_pattern_length, edge_pattern) = if matches!(
                    entity,
                    EntityType::Line(_)
                        | EntityType::Circle(_)
                        | EntityType::Arc(_)
                        | EntityType::Ellipse(_)
                        | EntityType::Spline(_)
                        | EntityType::LwPolyline(_)
                        | EntityType::Polyline2D(_)
                        | EntityType::Ray(_)
                        | EntityType::XLine(_)
                ) || matches!(entity, EntityType::Polyline3D(_)) && display_options.linetype_3d_pline != 0
                {
                    (pattern_length, pattern)
                } else {
                    (0.0, [0.0; 8])
                };
                if !local_pts.is_empty() {
                    let (snap, keys, tangents) = if is_first {
                        is_first = false;
                        (
                            snap_pts.clone(),
                            key_vertices.clone(),
                            te.tangent_geoms.clone(),
                        )
                    } else {
                        (Vec::new(), Vec::new(), Vec::new())
                    };
                    let point_marker =
                        crate::entities::point::relative_marker_spec(entity, document);

                    let has_arc = te
                        .tangent_geoms
                        .iter()
                        .any(|tg| matches!(tg, TangentGeom::Arc { .. }));
                    let can_split = !is_thick_extrusion
                        && fill_tris.is_empty()
                        && matches!(
                            entity,
                            EntityType::LwPolyline(_) | EntityType::Polyline2D(_)
                        );

                    if has_arc
                        && can_split
                        && !polyline_walks_one_dash_path(entity, document, edge_pattern_length)
                    {
                        let seg_widths = polyline_segment_widths(entity);
                        let ww = polyline_band_width(entity, document.header.fill_mode);
                        out.extend(split_mixed_polyline(
                            &te.tangent_geoms,
                            &keys,
                            &name,
                            edge_color,
                            selected,
                            edge_pattern_length,
                            edge_pattern,
                            edge_weight_px,
                            snap,
                            point_marker,
                            true,
                            &seg_widths,
                            ww,
                            pick_tris,
                            pick_tris_low,
                        ));
                    } else {
                        let world_width = polyline_band_width(entity, document.header.fill_mode);
                        let tangent_from_points = point_marker.is_none()
                            && world_width <= 0.0
                            && local_pts.len() == 2
                            && keys.len() == 2
                            && pick_tris.is_empty()
                            && matches!(
                                tangents.as_slice(),
                                [TangentGeom::Line { p1, p2 }]
                                if *p1 == local_pts[0]
                                    && *p2 == local_pts[1]
                                    && p1.iter().chain(p2).all(|v| v.is_finite())
                            );
                        let tangent_geoms = if tangent_from_points {
                            Vec::new()
                        } else {
                            tangents
                        };
                        out.push(WireModel {
                            point_marker: point_marker.map(Box::new),
                            world_width,
                            fill_is_3d,
                            tangent_from_points,
                            plinegen: !vertex_runs,
                            name: name.clone(),
                            color: edge_color,
                            selected,
                            line_weight_px: edge_weight_px,
                            style: crate::display::wire_model::WireStyle {
                                pattern_length: edge_pattern_length,
                                pattern: edge_pattern,
                                ..Default::default()
                            }
                            .into_optional(),
                            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                                points: local_pts.into(),
                                points_low: local_pts_low.into(),
                                key_vertices: keys,
                                extras: crate::display::wire_model::WireExtras {
                                    snap_pts: snap,
                                    tangent_geoms,
                                    pick_tris,
                                    pick_tris_low,
                                    ..Default::default()
                                }
                                .into_optional(),
                            }),
                            ..Default::default()
                        });
                    }
                }

                if !fill_tris.is_empty() {
                    let (snap, keys, tangents) = if is_first {
                        (
                            snap_pts.clone(),
                            key_vertices.clone(),
                            te.tangent_geoms.clone(),
                        )
                    } else {
                        (Vec::new(), Vec::new(), Vec::new())
                    };
                    out.push(WireModel {
                        name: name.clone(),
                        color,
                        selected,
                        line_weight_px,
                        fill_is_3d,
                        fill_is_2d_solid: matches!(entity, EntityType::Solid(_)),
                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                            key_vertices: keys,
                            extras: crate::display::wire_model::WireExtras {
                                snap_pts: snap,
                                tangent_geoms: tangents,
                                fill_tris,
                                fill_tris_low,
                                solid_normal: match entity {
                                    EntityType::Solid(solid) => Some([
                                        solid.normal.x as f32,
                                        solid.normal.y as f32,
                                        solid.normal.z as f32,
                                    ]),
                                    _ => None,
                                },
                                ..Default::default()
                            }
                            .into_optional(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    });
                }

                if out.is_empty() {
                    out.push(WireModel {
                        name,
                        color,
                        selected,
                        line_weight_px,
                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                            key_vertices,
                            extras: crate::display::wire_model::WireExtras {
                                snap_pts,
                                tangent_geoms: te.tangent_geoms,
                                ..Default::default()
                            }
                            .into_optional(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    });
                }

                return out;
            }

            RenderObject::BoundaryLines {
                points,
                stations,
                point_segments,
                station_pieces,
                source_length,
                plinegen,
                separate_runs,
                solid,
            } => {
                let (local_pts, local_pts_low) = points_to_ds(points);
                let key_vertices = te.key_vertices.into_iter().collect();
                let station_data = crate::display::wire_model::encode_pattern_stations(
                    stations,
                    source_length,
                    &point_segments,
                    &station_pieces,
                );
                let base = WireModel {
                    name,
                    color,
                    selected,
                    line_weight_px,
                    plinegen,
                    style: crate::display::wire_model::WireStyle {
                        pattern_length,
                        pattern,
                        ..Default::default()
                    }
                    .into_optional(),
                    geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                        points: local_pts.into(),
                        points_low: local_pts_low.into(),
                        key_vertices,
                        extras: crate::display::wire_model::WireExtras {
                            snap_pts: te.snap_pts,
                            tangent_geoms: te.tangent_geoms,
                            pattern_stations: station_data,
                            ..Default::default()
                        }
                        .into_optional(),
                    }),
                    ..Default::default()
                };
                let mut wires = Vec::new();
                if separate_runs {
                    let mut start = 0;
                    while start < base.points.len() {
                        let end = base.points[start..]
                            .iter()
                            .position(|point| point[0].is_nan())
                            .map_or(base.points.len(), |offset| start + offset);
                        if end > start + 1 {
                            // Snap and pick data ride on one wire only.
                            wires.push(WireModel {
                                plinegen: true,
                                geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                                    points: base.points[start..end].to_vec().into(),
                                    points_low: base
                                        .points_low
                                        .iter()
                                        .skip(start)
                                        .take(end - start)
                                        .collect::<Vec<_>>()
                                        .into(),
                                    // Every other buffer `base` carries is empty.
                                    ..Default::default()
                                }),
                                ..base.clone()
                            });
                        }
                        start = end + 1;
                    }
                } else if !base.points.is_empty() {
                    wires.push(base.clone());
                }
                if !solid.is_empty() || (separate_runs && wires.is_empty()) {
                    let (solid_pts, solid_pts_low) = points_to_ds(solid);
                    let mut solid_wire = WireModel {
                        style: None,
                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                            points: solid_pts.into(),
                            points_low: solid_pts_low.into(),
                            key_vertices: base.key_vertices.clone(),
                            extras: crate::display::wire_model::WireExtras {
                                snap_pts: base.snap_pts.clone(),
                                tangent_geoms: base.tangent_geoms.clone(),
                                ..Default::default()
                            }
                            .into_optional(),
                        }),
                        ..base
                    };
                    if !separate_runs {
                        solid_wire.clear_snap_pts();
                        solid_wire.clear_tangent_geometry();
                        solid_wire.key_vertices = Vec::new();
                    }
                    wires.push(solid_wire);
                } else if separate_runs {
                    if let Some(first) = wires.first_mut() {
                        first.set_snap_pts(base.snap_pts.clone());
                        first.set_tangent_geoms(base.tangent_geoms.clone());
                        first.key_vertices = base.key_vertices.clone();
                    }
                }
                return wires;
            }

            RenderObject::SegmentedLines(points) => {
                let (local_pts, local_pts_low) = points_to_ds(points);
                let snap_pts = te.snap_pts;
                let key_vertices: Vec<[f64; 3]> = te.key_vertices.into_iter().collect();
                // A wide polyline with PLINEGEN=0 arrives here: same shader-band
                // treatment as the Contour arm, restarting the dash per segment.
                let (pick_tris, pick_tris_low) = points_to_ds(te.pick_tris);
                let is_thick_extrusion = matches!(
                    entity,
                    EntityType::LwPolyline(p) if p.thickness.abs() > 1e-10
                ) || matches!(
                    entity,
                    EntityType::Polyline2D(p) if p.thickness.abs() > 1e-10
                );
                let can_split = !is_thick_extrusion
                    && matches!(
                        entity,
                        EntityType::LwPolyline(_) | EntityType::Polyline2D(_)
                    );
                let has_arc = te
                    .tangent_geoms
                    .iter()
                    .any(|tg| matches!(tg, TangentGeom::Arc { .. }));

                if has_arc
                    && can_split
                    && !polyline_walks_one_dash_path(entity, document, pattern_length)
                {
                    let edge_color = color;
                    let point_marker =
                        crate::entities::point::relative_marker_spec(entity, document);
                    let seg_widths = polyline_segment_widths(entity);
                    let ww = polyline_band_width(entity, document.header.fill_mode);
                    return split_mixed_polyline(
                        &te.tangent_geoms,
                        &key_vertices,
                        &name,
                        edge_color,
                        selected,
                        pattern_length,
                        pattern,
                        line_weight_px,
                        snap_pts,
                        point_marker,
                        false,
                        &seg_widths,
                        ww,
                        pick_tris,
                        pick_tris_low,
                    );
                }
                return vec![WireModel {
                    world_width: polyline_band_width(entity, document.header.fill_mode),
                    name,
                    color,
                    selected,
                    line_weight_px,
                    plinegen: false,
                    style: crate::display::wire_model::WireStyle {
                        pattern_length,
                        pattern,
                        ..Default::default()
                    }
                    .into_optional(),
                    geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                        points: local_pts.into(),
                        points_low: local_pts_low.into(),
                        key_vertices,
                        extras: crate::display::wire_model::WireExtras {
                            snap_pts,
                            tangent_geoms: te.tangent_geoms,
                            pick_tris,
                            pick_tris_low,
                            ..Default::default()
                        }
                        .into_optional(),
                    }),
                    ..Default::default()
                }];
            }

            RenderObject::TaperedLines(points, widths) => {
                let has_arc = te
                    .tangent_geoms
                    .iter()
                    .any(|tg| matches!(tg, TangentGeom::Arc { .. }));
                let can_split = matches!(
                    entity,
                    EntityType::LwPolyline(_) | EntityType::Polyline2D(_)
                );
                let (pick_tris, pick_tris_low) = points_to_ds(te.pick_tris);
                let world_width = widths.iter().copied().fold(0.0f32, f32::max);
                let key_vertices: Vec<[f64; 3]> = te.key_vertices.into_iter().collect();

                if has_arc && can_split {
                    let seg_widths = polyline_segment_widths(entity);
                    return split_mixed_polyline(
                        &te.tangent_geoms,
                        &key_vertices,
                        &name,
                        color,
                        selected,
                        pattern_length,
                        pattern,
                        line_weight_px,
                        te.snap_pts,
                        None,
                        true,
                        &seg_widths,
                        world_width,
                        pick_tris,
                        pick_tris_low,
                    );
                }

                // A wide polyline whose width varies: one continuous band wire
                // carrying a per-point width; the shader interpolates each
                // segment's two endpoint widths. `world_width` (the widest edge)
                // stays as the constant fallback for PDF export + a hairline
                // floor when zoomed out.
                let (local_pts, local_pts_low) = points_to_ds(points);
                let snap_pts = te.snap_pts;
                return vec![WireModel {
                    world_width,
                    name,
                    color,
                    selected,
                    line_weight_px,
                    style: crate::display::wire_model::WireStyle {
                        pattern_length,
                        pattern,
                        ..Default::default()
                    }
                    .into_optional(),
                    geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                        points: local_pts.into(),
                        points_low: local_pts_low.into(),
                        key_vertices,
                        extras: crate::display::wire_model::WireExtras {
                            snap_pts,
                            tangent_geoms: te.tangent_geoms,
                            taper_widths: widths,
                            pick_tris,
                            pick_tris_low,
                            ..Default::default()
                        }
                        .into_optional(),
                    }),
                    ..Default::default()
                }];
            }
        }
    }

    // ── Fallback for Viewport / Insert / Hatch / Ole2Frame ────────────────
    let (mut points_f64, snap_pts, tangent_geoms, mut key_vertices) = fallback_geometry(entity);
    // A clipped viewport's frame follows its clip boundary; a boundary kept
    // with the clipping off draws the rectangle, as the viewport shows.
    if let EntityType::Viewport(viewport) = entity {
        if crate::entities::viewport::is_clipped(viewport) {
            let polygon = crate::scene::project::clip_boundary_polygon_for_document(
                document,
                viewport.clip_boundary_handle,
                viewport.center.z as f32,
            );
            if polygon.len() >= 3 {
                let polygon: Vec<[f64; 3]> = polygon
                    .into_iter()
                    .map(|point| [point[0] as f64, point[1] as f64, point[2] as f64])
                    .collect();
                points_f64 = polygon.clone();
                points_f64.push(polygon[0]);
                key_vertices = polygon;
            }
        }
    }
    // `points_f64` are absolute world coords; split into the double-single
    // high/low pair so the outline reconstructs to f64 precision at UTM scale
    // (a NaN separator stays NaN in both buffers).
    let mut points: Vec<[f32; 3]> = Vec::with_capacity(points_f64.len());
    let mut points_low: Vec<[f32; 3]> = Vec::with_capacity(points_f64.len());
    for [x, y, z] in &points_f64 {
        if !x.is_finite() || !y.is_finite() {
            points.push([f32::NAN, f32::NAN, f32::NAN]);
            points_low.push([0.0; 3]);
            continue;
        }
        let (hx, lx) = split_ds(*x);
        let (hy, ly) = split_ds(*y);
        let (hz, lz) = split_ds(*z);
        points.push([hx, hy, hz]);
        points_low.push([lx, ly, lz]);
    }
    // fallback_geometry still emits offset-relative f32 snap points; widen to
    // f64 for the WireModel's double-single-era snap buffer.
    let snap_pts: Vec<(glam::DVec3, SnapHint)> = snap_pts
        .into_iter()
        .map(|(p, h)| (p.as_dvec3(), h))
        .collect();
    // A paper viewport is picked by its frame only: a click inside it starts
    // a selection window, as on the rest of the sheet (#4771).
    let (pick_tris, pick_tris_low) = (Vec::new(), Vec::new());
    let mut wires = vec![WireModel {
        name,
        color,
        selected,
        line_weight_px,
        style: crate::display::wire_model::WireStyle {
            pattern_length,
            pattern,
            ..Default::default()
        }
        .into_optional(),
        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
            points: points.into(),
            points_low: points_low.into(),
            key_vertices,
            extras: crate::display::wire_model::WireExtras {
                snap_pts,
                tangent_geoms,
                pick_tris,
                pick_tris_low,
                ..Default::default()
            }
            .into_optional(),
        }),
        ..Default::default()
    }];
    if matches!(entity, EntityType::Region(_)) {
        // Reuse the analytical boundary decomposition without applying EXPLODE:
        // the document stays untouched and every piece retains the REGION's
        // source handle. Separate wires keep holes and disconnected edges from
        // acquiring fictitious joining segments or chord midpoint snaps.
        for piece in crate::scene::explode::explode_entity(entity, document) {
            let mut boundary = tessellate(
                document,
                handle,
                &piece,
                selected,
                entity_color,
                pattern_length,
                pattern,
                line_weight_px,
                anno_scale,
                annotation_scale_handle,
                world_per_pixel,
                bg_color,
                force_text_strokes,
                display_options,
            );
            for wire in &mut boundary {
                // The mesh still owns display and plotting. Exact boundary
                // pieces supply ordinary snaps and edge-only acquisition even
                // when a command does not accept mesh surface hits.
                wire.display_visible = false;
                wire.plot_visible = false;
                wire.snap_only = true;
                wire.region_boundary_click = true;
            }
            wires.extend(boundary);
        }
    }
    wires
}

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
        false,
        [1.0; 4],
        0.0,
        [0.0; 8],
        1.0,
        1.0,
        None,
        None,
        [0.0, 0.0, 0.0, 1.0],
        true,
        Default::default(),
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

/// Convert a document `Color` to RGBA, falling back to `inherited` for
/// `ByLayer` / `ByBlock` (assumes those are already resolved upstream).
pub fn color_or_inherit(c: &AcadColor, inherited: [f32; 4]) -> [f32; 4] {
    match c.rgb() {
        Some(_) => {
            let [r, g, b, _] = crate::display::tess_util::aci_to_rgba(c);
            [r, g, b, inherited[3]]
        }
        None => inherited,
    }
}

// ── Entity Z helper ───────────────────────────────────────────────────────

/// Extract the Z elevation from a text, mtext or attribute entity.
pub fn entity_z(entity: &EntityType) -> f32 {
    match entity {
        EntityType::Text(t) => t.insertion_point.z as f32,
        EntityType::MText(t) => t.insertion_point.z as f32,
        EntityType::AttributeEntity(a) => a.insertion_point.z as f32,
        EntityType::AttributeDefinition(a) => a.insertion_point.z as f32,
        _ => 0.0,
    }
}

/// Shader band width, or zero while FILLMODE draws the kernel boundary.
pub fn polyline_band_width(entity: &EntityType, fill_mode: bool) -> f32 {
    let thick = match entity {
        EntityType::LwPolyline(p) => p.thickness.abs() > 1e-10,
        EntityType::Polyline2D(p) => p.thickness.abs() > 1e-10,
        _ => true,
    };
    let w = polyline_max_width(entity);
    if fill_mode && !thick && w > 1e-9 {
        w as f32
    } else {
        0.0
    }
}

/// The widest start / end width of a 2-D polyline (0 for other entities).
fn polyline_max_width(entity: &EntityType) -> f64 {
    match entity {
        EntityType::LwPolyline(p) => p.vertices.iter().fold(p.constant_width, |w, v| {
            w.max(v.start_width).max(v.end_width)
        }),
        EntityType::Polyline2D(p) => p
            .vertices
            .iter()
            .fold(p.start_width.max(p.end_width), |w, v| {
                w.max(v.start_width).max(v.end_width)
            }),
        _ => 0.0,
    }
}

// ── Fallback geometry (Viewport, Insert, Hatch outline, Ole2Frame) ───────
//
// Per-entity blocks have moved to their respective `entities/*.rs` files
// (Viewport, Insert, Hatch, Ole2Frame) via the `FallbackTess` trait. This
// function stays as the dispatcher used by the main `tessellate()` path.

use crate::entities::traits::FallbackTess;
use crate::display::tess_util::FallbackGeometry as Geometry;

fn fallback_geometry(entity: &EntityType) -> Geometry {
    match entity {
        EntityType::Viewport(vp) => vp.fallback_geometry(),
        EntityType::Insert(ins) => ins.fallback_geometry(),
        EntityType::Hatch(h) => h.fallback_geometry(),
        EntityType::Ole2Frame(ole) => ole.fallback_geometry(),
        // Modeler solids render as meshes (solid3d_tess). Their wire path
        // contributes only the pre-computed edge wires (empty for binary SAB)
        // plus an insertion snap — never the placeholder segment below, which
        // would otherwise draw a stray 1-unit line at the origin next to the
        // solid.
        EntityType::Solid3D(_)
        | EntityType::Region(_)
        | EntityType::Body(_)
        | EntityType::Surface(_) => {
            let mut snap = vec![];
            // The stored point only: deriving a deferred one parses the body,
            // which the open path deliberately skips. A deferred point stays
            // at the origin until resolved, so it gets no snap.
            let stored = match entity {
                EntityType::Solid3D(s) if !s.acis_data.reference_point_deferred => {
                    Some(s.point_of_reference)
                }
                EntityType::Region(r) if !r.acis_data.reference_point_deferred => {
                    Some(r.point_of_reference)
                }
                EntityType::Body(b) if !b.acis_data.reference_point_deferred => {
                    Some(b.point_of_reference)
                }
                EntityType::Surface(s) => Some(s.point_of_reference),
                _ => None,
            };
            if let Some(p) = stored {
                snap.push((
                    Vec3::new((p.x) as f32, (p.y) as f32, (p.z) as f32),
                    SnapHint::Insertion,
                ));
            }
            (vec![], snap, vec![], vec![])
        }
        // An object the drawing keeps but no drawable geometry comes from (a
        // proxy, or an application object whose saved display shows nothing)
        // draws nothing, as it shows nothing in the drawing. The placeholder
        // segment below would be a stray 1-unit line at the origin, which
        // ZOOM Extents reaches for.
        EntityType::Extended(_) | EntityType::Unknown(_) => (vec![], vec![], vec![], vec![]),
        _ => {
            let s = 0.5_f64;
            (vec![[-s, 0.0, 0.0], [s, 0.0, 0.0]], vec![], vec![], vec![])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hatch_osnap_adds_hidden_pattern_strokes_only_when_enabled() {
        use document::entities::hatch::HatchPatternLine;
        use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
        use document::types::Vector2;

        let mut hatch = Hatch::new();
        hatch.is_solid = false;
        hatch.pattern.name = "TEST".into();
        hatch.pattern.lines = vec![HatchPatternLine {
            angle: 0.0,
            base_point: Vector2::new(0.0, 1.0),
            offset: Vector2::new(0.0, 2.0),
            dash_lengths: Vec::new(),
        }];
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            vec![Vector2::new(0.0, 0.0), Vector2::new(10.0, 0.0),
                Vector2::new(10.0, 10.0), Vector2::new(0.0, 10.0)],
            true,
        )));
        hatch.paths.push(path);
        let entity = EntityType::Hatch(Box::new(hatch));
        let doc = Document::new();
        let build = |display_options| tessellate(
            &doc, Handle::new(123), &entity, false, [1.0; 4], 0.0, [0.0; 8],
            1.0, 1.0, None, None, [0.0, 0.0, 0.0, 1.0], false, display_options,
        );
        let off = build(Default::default());
        assert!(off.is_empty());
        let wires = build(crate::scene::cache::block_cache::DisplayOptions {
            hatch_osnap: true,
            ..Default::default()
        });
        let [wire] = wires.as_slice() else { panic!("expected a hatch pattern snap wire") };
        assert!(wire.snap_only && !wire.display_visible && !wire.plot_visible);
        assert!(wire.key_vertices.len() > 3);
        assert_eq!(wire.tangent_geoms.len(), wire.key_vertices.split(|point| point[0].is_nan()).count());
        for stroke in wire.key_vertices.split(|point| point[0].is_nan()) {
            let [start, end] = stroke else { panic!("expected a clipped stroke") };
            assert_eq!(start[1], end[1]);
            assert!(start[1] > 0.0 && start[1] < 10.0);
        }

        use crate::snap::{SnapType, Snapper};
        let mut snapper = Snapper::default();
        snapper.enabled = [SnapType::Midpoint].into_iter().collect();
        let a = glam::DVec3::from_array(wire.key_vertices[0]);
        let b = glam::DVec3::from_array(wire.key_vertices[1]);
        let mid = (a + b) * 0.5;
        let snap = |wires: &Vec<WireModel>| {
            snapper.snap(
                mid,
                iced::Point::new(500.0 + mid.x as f32 * 10.0, 500.0 - mid.y as f32 * 10.0),
                wires,
                glam::Mat4::from_scale(glam::Vec3::splat(0.02)),
                glam::DVec3::ZERO,
                iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(1000.0, 1000.0)),
                glam::Vec3::ZERO,
                (glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z),
                None,
            )
        };
        assert!(snap(&off).is_none());
        let hit = snap(&wires).expect("pattern stroke midpoint when enabled");
        assert_eq!(hit.snap_type, SnapType::Midpoint);
        assert_eq!(hit.source_handle(), Some(Handle::new(123)));
    }

    #[test]
    fn none_arrow_draws_what_its_block_holds() {
        // A drawing's "_NONE" holding a 0.25 circle, which AutoCAD 2025 draws.
        let mut doc = Document::new();
        let circle =
            document::entities::Circle::from_center_radius(document::types::Vector3::ZERO, 0.25);
        crate::entities::doc_edit::define_block_raw_doc(
            &mut doc,
            "_NONE",
            document::types::Vector3::ZERO,
            &[EntityType::Circle(circle)],
        );
        let handle = doc.block_records.get("_NONE").unwrap().handle;
        let ArrowKind::Custom { size, lines, .. } = arrow_from_block(&doc, handle, 50.0) else {
            panic!("a non-empty \"_NONE\" draws its contents");
        };
        assert_eq!(size, 50.0);
        let reach = lines
            .iter()
            .map(|p| Vec3::from_array(*p).length())
            .fold(0.0_f32, f32::max);
        assert!((reach - 0.25).abs() < 1e-3, "circle radius {reach}");

        // AutoCAD's own "_None" is empty: no arrow.
        let mut doc = Document::new();
        crate::entities::doc_edit::define_block_raw_doc(&mut doc, "_None", document::types::Vector3::ZERO, &[]);
        let handle = doc.block_records.get("_None").unwrap().handle;
        assert!(matches!(
            arrow_from_block(&doc, handle, 50.0),
            ArrowKind::None
        ));
    }

    #[test]
    fn arrow_name_mapping_covers_preview_kinds() {
        // Pins the shared name→kind contract the dimstyle preview relies on.
        assert!(matches!(
            arrow_from_block_name(Some("OPEN"), 1.0),
            ArrowKind::Open { .. }
        ));
        assert!(matches!(
            arrow_from_block_name(Some("DOT"), 1.0),
            ArrowKind::Dot { filled: true, .. }
        ));
        assert!(matches!(
            arrow_from_block_name(Some("ARCHTICK"), 1.0),
            ArrowKind::Tick { .. }
        ));
        assert!(matches!(
            arrow_from_block_name(Some("OBLIQUE"), 1.0),
            ArrowKind::Tick { width, .. } if width == 0.0
        ));
        assert!(matches!(
            arrow_from_block_name(Some("NONE"), 1.0),
            ArrowKind::None
        ));
        // Unknown / empty names fall back to the standard filled triangle.
        assert!(matches!(
            arrow_from_block_name(Some("NOPE"), 1.0),
            ArrowKind::Triangle { filled: true, .. }
        ));
        assert!(matches!(
            arrow_from_block_name(None, 1.0),
            ArrowKind::Triangle { filled: true, .. }
        ));
    }

    #[test]
    fn arch_tick_is_a_band_as_wide_as_its_block() {
        // AutoCAD 2025's "_ArchTick": an LWPOLYLINE (-0.5,-0.5)→(0.5,0.5) of
        // constant width 0.15, here at DIMASZ 2 × DIMSCALE 100.
        let mut g = DimGeom::new();
        append_arrow(
            &mut g,
            Vec3::ZERO,
            Vec3::X,
            &arrow_from_block_name(Some("ARCHTICK"), 200.0),
        );
        assert_eq!(g.arrow_fill.len(), 6);
        let along = Vec3::new(1.0, 1.0, 0.0).normalize();
        let across = Vec3::new(-1.0, 1.0, 0.0).normalize();
        let (mut half_len, mut half_width) = (0.0_f32, 0.0_f32);
        for p in &g.arrow_fill {
            let p = Vec3::from_array(*p);
            half_len = half_len.max(p.dot(along).abs());
            half_width = half_width.max(p.dot(across).abs());
        }
        assert!((half_len - 100.0 * std::f32::consts::SQRT_2).abs() < 1e-3);
        assert!((half_width - 15.0).abs() < 1e-3, "half width {half_width}");

        // "_Oblique" is a LINE: no band.
        let mut g = DimGeom::new();
        append_arrow(
            &mut g,
            Vec3::ZERO,
            Vec3::X,
            &arrow_from_block_name(Some("OBLIQUE"), 200.0),
        );
        assert!(g.arrow_fill.is_empty());
    }

    #[test]
    fn origin_arrows_draw_their_blocks() {
        // The "_Origin" / "_Origin2" blocks AutoCAD 2025 writes, at unit size:
        //   _Origin:  CIRCLE r=0.5, LINE (0,0)->(-1,0)
        //   _Origin2: CIRCLE r=0.5, CIRCLE r=0.25, LINE (-0.5,0)->(-1,0)
        // Open circles, no fill; the block's -X runs back along the leader.
        let runs = |name: &str| {
            let mut g = DimGeom::new();
            append_arrow(
                &mut g,
                Vec3::ZERO,
                Vec3::X,
                &arrow_from_block_name(Some(name), 100.0),
            );
            assert!(g.arrow_fill.is_empty(), "{name} is not filled");
            g.dim_lines
                .split(|p| p[0].is_nan())
                .map(|run| run.to_vec())
                .collect::<Vec<_>>()
        };
        let is_circle = |run: &[[f32; 3]], r: f32| {
            run.len() > 8 && run.iter().all(|p| ((p[0].hypot(p[1])) - r).abs() < 1.0e-3)
        };
        let is_stroke = |run: &[[f32; 3]], from: f32, to: f32| {
            run.len() == 2
                && (run[0][0] - from).abs() < 1.0e-3
                && (run[1][0] - to).abs() < 1.0e-3
                && run.iter().all(|p| p[1].abs() < 1.0e-3)
        };

        let origin = runs("_Origin");
        assert_eq!(origin.len(), 2, "_Origin: one circle and one stroke");
        assert!(
            is_circle(&origin[0], 50.0),
            "_Origin circle has radius 0.5 × size"
        );
        assert!(
            is_stroke(&origin[1], 0.0, 100.0),
            "_Origin stroke runs centre → 1.0"
        );

        let origin2 = runs("_Origin2");
        assert_eq!(origin2.len(), 3, "_Origin2: two circles and one stroke");
        assert!(is_circle(&origin2[0], 50.0) && is_circle(&origin2[1], 25.0));
        assert!(
            is_stroke(&origin2[2], 50.0, 100.0),
            "_Origin2 stroke runs 0.5 → 1.0"
        );
    }

    #[test]
    fn split_mixed_polyline_straight_lines_have_taper_widths() {
        let tg_line = TangentGeom::Line {
            p1: [0.0, 0.0, 0.0],
            p2: [10.0, 0.0, 0.0],
        };
        let tg_arc = TangentGeom::Arc {
            center: [10.0, 5.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 5.0,
            start_angle: -std::f64::consts::FRAC_PI_2,
            end_angle: 0.0,
        };
        let tgs = vec![tg_line, tg_arc];
        let kv = vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [15.0, 5.0, 0.0]];
        let seg_widths = vec![(0.0f32, 10.0f32), (10.0f32, 20.0f32)];

        let wires = split_mixed_polyline(
            &tgs,
            &kv,
            "mixed",
            [1.0, 1.0, 1.0, 1.0],
            false,
            0.0,
            [0.0; 8],
            1.0,
            Vec::new(),
            None,
            true,
            &seg_widths,
            20.0,
            Vec::new(),
            Vec::new(),
        );

        // Arc wire + Line wire
        assert_eq!(wires.len(), 2);
        let arc_wire = &wires[0];
        assert_eq!(arc_wire.taper_widths.first().copied(), Some(10.0));
        assert_eq!(arc_wire.taper_widths.last().copied(), Some(20.0));

        let line_wire = &wires[1];
        assert_eq!(line_wire.taper_widths, vec![0.0, 10.0]);
        assert_eq!(line_wire.world_width, 10.0);
    }

    #[test]
    fn split_mixed_polyline_keeps_exact_line_intersections() {
        let tangents = vec![
            TangentGeom::Line {
                p1: [-10.0, 0.0, 0.0],
                p2: [0.0, 0.0, 0.0],
            },
            TangentGeom::Arc {
                center: [0.0, 4.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 4.0,
                start_angle: -std::f64::consts::FRAC_PI_2,
                end_angle: std::f64::consts::FRAC_PI_2,
            },
            TangentGeom::Line {
                p1: [0.0, 8.0, 0.0],
                p2: [10.0, 8.0, 0.0],
            },
        ];
        let vertices = vec![
            [-10.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 8.0, 0.0],
            [10.0, 8.0, 0.0],
        ];
        let wires = split_mixed_polyline(
            &tangents,
            &vertices,
            "mixed",
            [1.0; 4],
            false,
            0.0,
            [0.0; 8],
            1.0,
            Vec::new(),
            None,
            true,
            &[(0.0, 0.0); 3],
            0.0,
            Vec::new(),
            Vec::new(),
        );
        let line_wire = wires
            .iter()
            .find(|wire| {
                wire.tangent_geoms
                    .iter()
                    .all(|geom| matches!(geom, TangentGeom::Line { .. }))
            })
            .expect("straight-segment wire");
        let circle = WireModel {
            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                extras: crate::display::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::PlanarCircle {
                        center: [5.0, 4.0, 0.0],
                        axis_x: [1.0, 0.0, 0.0],
                        axis_y: [0.0, 1.0, 0.0],
                        radius: 5.0,
                    }],
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        };

        let mut points = crate::snap::exact_curve_intersections(line_wire, &circle)
            .expect("analytical intersections");
        points.sort_by(|left, right| left.x.total_cmp(&right.x));
        assert_eq!(points.len(), 2, "unexpected intersections: {points:?}");
        assert!((points[0] - glam::DVec3::new(2.0, 8.0, 0.0)).length() < 1.0e-9);
        assert!((points[1] - glam::DVec3::new(8.0, 8.0, 0.0)).length() < 1.0e-9);
    }

    #[test]
    fn split_mixed_polyline_zero_width_segments_after_tapered_segment() {
        let tg_line = TangentGeom::Line {
            p1: [0.0, 0.0, 0.0],
            p2: [10.0, 0.0, 0.0],
        };
        let tg_arc1 = TangentGeom::Arc {
            center: [10.0, 5.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 5.0,
            start_angle: -std::f64::consts::FRAC_PI_2,
            end_angle: 0.0,
        };
        let tg_arc2 = TangentGeom::Arc {
            center: [15.0, 10.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 5.0,
            start_angle: -std::f64::consts::FRAC_PI_2,
            end_angle: 0.0,
        };
        let tgs = vec![tg_line, tg_arc1, tg_arc2];
        let kv = vec![
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [15.0, 5.0, 0.0],
            [20.0, 10.0, 0.0],
        ];
        // Segment 0 has width (2.0, 0.0), segment 1 and 2 have width (0.0, 0.0)
        let seg_widths = vec![(2.0f32, 0.0f32), (0.0f32, 0.0f32), (0.0f32, 0.0f32)];

        let wires = split_mixed_polyline(
            &tgs,
            &kv,
            "taper_then_zero",
            [1.0, 1.0, 1.0, 1.0],
            false,
            0.0,
            [0.0; 8],
            1.0,
            Vec::new(),
            None,
            true,
            &seg_widths,
            2.0,
            Vec::new(),
            Vec::new(),
        );

        // 1 batched arc wire (2 arcs) + 1 line wire = 2 wires
        assert_eq!(wires.len(), 2);
        let arcs = &wires[0];
        let line = &wires[1];

        // Arcs must have world_width = 0.0 and empty taper_widths
        assert_eq!(arcs.world_width, 0.0);
        assert!(arcs.taper_widths.is_empty());

        let insts = crate::scene::pipeline::circle_gpu::extract_circle_instances(arcs, 0.0)
            .expect("batched arc instances");
        assert_eq!(insts.len(), 2);
        for inst in &insts {
            assert_eq!(inst.start_width, 0.0);
            assert_eq!(inst.params[3], 0.0);
        }

        // Straight line must have world_width = 2.0 and taper_widths = [2.0, 0.0]
        assert_eq!(line.world_width, 2.0);
        assert_eq!(line.taper_widths, vec![2.0, 0.0]);
    }

    #[test]
    fn split_mixed_polyline_reversed_arc_aligns_endpoints() {
        // Clockwise arc from (10.0, 0.0) to (15.0, 5.0).
        // bulge_arc_to_tangent inverts angles so start_angle is at (15.0, 5.0) and end_angle at (10.0, 0.0).
        let tg_arc_reversed = TangentGeom::Arc {
            center: [10.0, 5.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 5.0,
            start_angle: 0.0, // at (15.0, 5.0) - physical end!
            end_angle: -std::f64::consts::FRAC_PI_2, // at (10.0, 0.0) - physical start!
        };
        let tgs = vec![tg_arc_reversed];
        let kv = vec![[10.0, 0.0, 0.0], [15.0, 5.0, 0.0]];
        let seg_widths = vec![(5.0f32, 25.0f32)]; // sw=5.0 at start, ew=25.0 at end

        let wires = split_mixed_polyline(
            &tgs,
            &kv,
            "arc_rev",
            [1.0, 1.0, 1.0, 1.0],
            false,
            0.0,
            [0.0; 8],
            1.0,
            Vec::new(),
            None,
            true,
            &seg_widths,
            25.0,
            Vec::new(),
            Vec::new(),
        );

        assert_eq!(wires.len(), 1);
        let arc_wire = &wires[0];
        // In CCW shader angles, start_angle is at (15.0, 5.0) which is physical end (ew = 25.0).
        // end_angle is at (10.0, 0.0) which is physical start (sw = 5.0).
        assert_eq!(arc_wire.taper_widths.first().copied(), Some(25.0));
        assert_eq!(arc_wire.taper_widths.last().copied(), Some(5.0));

        let inst = crate::scene::pipeline::circle_gpu::extract_circle_instance(arc_wire, 0.0)
            .expect("arc instance extracted");
        // start_width is at start_angle (physical end, 25.0)
        assert_eq!(inst.start_width, 25.0);
        // params.w (end_width) is at end_angle (physical start, 5.0)
        assert_eq!(inst.params[3], 5.0);
    }

    #[test]
    fn split_mixed_polyline_batches_uniform_arcs_and_separates_ultra_flat() {
        let mut tgs = Vec::new();
        for i in 0..50 {
            tgs.push(TangentGeom::Arc {
                center: [i as f64 * 10.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 5.0,
                start_angle: 0.0,
                end_angle: 0.5,
            });
        }
        // Two ultra-flat arcs (sweep < ANALYTIC_MIN_ARC_SWEEP) should batch
        // into their own fallback WireModel rather than disabling circle_gpu
        // for the 50 normal arcs.
        for _ in 0..2 {
            tgs.push(TangentGeom::Arc {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 500_000.0,
                start_angle: 3.141591,
                end_angle: -3.141591,
            });
        }

        let wires = split_mixed_polyline(
            &tgs,
            &[],
            "many_arcs",
            [1.0; 4],
            false,
            0.0,
            [0.0; 8],
            1.0,
            Vec::new(),
            None,
            true,
            &[],
            0.0,
            Vec::new(),
            Vec::new(),
        );

        assert_eq!(wires.len(), 2, "expected 1 analytical + 1 fallback arc batch");
        assert!(crate::scene::pipeline::circle_gpu::can_extract_circle_instances(&wires[0]));
        let insts = crate::scene::pipeline::circle_gpu::extract_circle_instances(&wires[0], 0.0)
            .expect("analytical batch extracts");
        assert_eq!(insts.len(), 50);

        assert!(!crate::scene::pipeline::circle_gpu::can_extract_circle_instances(&wires[1]));
        assert_eq!(wires[1].tangent_geoms.len(), 2);
    }

    #[test]
    fn a_dot_point_draws_two_strokes_without_a_diagonal() {
        // Inside a block a dot point is sized in world units (no
        // world-per-pixel), so a strip joining its strokes shows a diagonal.
        let mut point = document::entities::Point::default();
        point.location = document::types::Vector3::new(10.0, 20.0, 0.0);
        let wires = tessellate(
            &document::Document::new(),
            Handle::new(123),
            &EntityType::Point(point),
            false,
            [1.0; 4],
            0.0,
            [0.0; 8],
            1.0,
            1.0,
            None,
            None,
            [0.0; 4],
            false,
            Default::default(),
        );
        let [wire] = &wires[..] else {
            panic!("a dot point is one wire");
        };
        let runs: Vec<&[[f32; 3]]> = wire
            .points
            .split(|p| p[0].is_nan())
            .filter(|run| !run.is_empty())
            .collect();
        assert_eq!(runs.len(), 2, "two strokes: {:?}", wire.points);
        assert!(runs.iter().all(|run| run.len() == 2));
        assert_eq!(runs[0][0][1], runs[0][1][1], "the first stroke is level");
        assert_eq!(runs[1][0][0], runs[1][1][0], "the second stroke is upright");
        assert_eq!(wire.points_low.len(), wire.points.len());
    }

    #[test]
    fn mtext_mask_and_frame_draw_on_text_with_run_less_strokes() {
        // An underline or a fraction rule is a run-less stroke, which sends
        // the text down the stroke route; its mask and frame are drawn there
        // too, exactly as for plain text.
        let wires = |value: &str, flags: i32| {
            let mut text = document::entities::MText::with_value(
                value,
                document::types::Vector3::new(0., 0., 0.),
            );
            text.height = 2.5;
            text.background_fill_flags = flags;
            text.background_color = document::types::Color::Index(1);
            tessellate(
                &document::Document::new(),
                Handle::new(123),
                &EntityType::MText(Box::new(text)),
                false,
                [1.0; 4],
                0.0,
                [0.0; 8],
                1.0,
                1.0,
                None,
                None,
                [0.0; 4],
                false,
                Default::default(),
            )
        };
        for value in ["plain", r"\Lunder\l", r"a\S1/2;"] {
            let bare = wires(value, 0);
            let fill = wires(value, 0x01);
            assert_eq!(fill.len(), bare.len() + 1, "{value}: fill");
            assert!(
                fill.iter()
                    .any(|w| !w.fill_tris.is_empty() && w.points.is_empty()),
                "{value}: the fill is a filled wire"
            );
            assert_eq!(wires(value, 0x03).len(), bare.len() + 1, "{value}: mask");
            assert_eq!(wires(value, 0x10).len(), bare.len() + 1, "{value}: frame");
        }
    }

    /// The mask stands the border offset off the text: with a factor of 1.05
    /// it is a tenth taller than the capitals, not as tall as the atlas tiles
    /// the glyphs are drawn from (#5847). Capitals or not, turned or not, the
    /// box reaches from the baseline to the cap height at least.
    #[test]
    fn mtext_mask_is_as_tall_as_its_text_and_the_border_offset() {
        let size = |value: &str, scale: f64, rotation: f64| {
            let mut text = document::entities::MText::with_value(
                value,
                document::types::Vector3::new(0., 0., 0.),
            );
            text.height = 100.;
            text.rotation = rotation;
            text.background_fill_flags = 0x03;
            text.background_scale = scale;
            let wires = tessellate(
                &document::Document::new(),
                Handle::new(123),
                &EntityType::MText(Box::new(text)),
                false,
                [1.0; 4],
                0.0,
                [0.0; 8],
                1.0,
                1.0,
                None,
                None,
                [0.0; 4],
                false,
                Default::default(),
            );
            let fill = wires
                .iter()
                .find(|wire| !wire.fill_tris.is_empty() && wire.points.is_empty())
                .expect("a mask");
            let side = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).hypot(a[1] - b[1]);
            // Corners 0, 1, 2 of the first triangle: along the text, then up.
            (side(fill.fill_tris[0], fill.fill_tris[1]), side(fill.fill_tris[1], fill.fill_tris[2]))
        };
        let (width, height) = size("MASK", 1.0, 0.0);
        assert!((height - 100.0).abs() < 1.0, "{height}");
        let (wide, tall) = size("MASK", 1.05, 0.0);
        assert!((tall - height - 10.0).abs() < 0.01 && (wide - width - 10.0).abs() < 0.01);
        let turned = size("MASK", 1.05, 0.7);
        assert!((turned.0 - wide).abs() < 0.1 && (turned.1 - tall).abs() < 0.1, "{turned:?}");
        assert!((size("ace", 1.05, 0.0).1 - tall).abs() < 0.1);
        assert!(size("gyp", 1.05, 0.0).1 > tall + 10.0);
    }

    /// Group 441 carries the mask's own transparency, packed with 0x02 in
    /// the top byte and the alpha in the low byte; the fill takes that
    /// alpha, and a mask with no explicit transparency stays opaque.
    #[test]
    fn mtext_mask_takes_its_transparency() {
        let fill_alpha = |transparency: i32| {
            let mut text = document::entities::MText::with_value(
                "MASK",
                document::types::Vector3::new(0., 0., 0.),
            );
            text.height = 2.5;
            text.background_fill_flags = 0x01;
            text.background_color = document::types::Color::Index(1);
            text.background_transparency = transparency;
            let wires = tessellate(
                &document::Document::new(),
                Handle::new(123),
                &EntityType::MText(Box::new(text)),
                false,
                [1.0; 4],
                0.0,
                [0.0; 8],
                1.0,
                1.0,
                None,
                None,
                [0.0, 0.0, 0.0, 1.0],
                false,
                Default::default(),
            );
            let [fill] = &wires
                .iter()
                .filter(|wire| !wire.fill_tris.is_empty() && wire.points.is_empty())
                .collect::<Vec<_>>()[..]
            else {
                panic!("one fill");
            };
            fill.color[3]
        };
        assert_eq!(fill_alpha(0), 1.0, "no transparency: opaque");
        assert!((fill_alpha(0x0200_0080) - 128.0 / 255.0).abs() < 1e-6, "half");
        assert_eq!(fill_alpha(0x0200_00ff), 1.0, "explicit opaque");
        assert_eq!(fill_alpha(0x0200_0000), 0.1, "never below 10 %");
        assert_eq!(fill_alpha(0x0100_0000), 1.0, "ByBlock: opaque");
    }

    /// The window's colour is a choice of colour, not a mask: bit 0 of the
    /// background setting turns the fill on, and bit 1 only says that the
    /// fill takes the window's colour. A text that keeps the choice with its
    /// mask turned off stores 2 and draws no fill, as the text of a
    /// multileader does with the same two settings (codes 292 and 291).
    #[test]
    fn mtext_with_the_window_colour_chosen_and_its_mask_off_draws_no_fill() {
        let fills = |flags: i32| {
            let mut text = document::entities::MText::with_value(
                "MASK",
                document::types::Vector3::new(0., 0., 0.),
            );
            text.height = 2.5;
            text.background_fill_flags = flags;
            text.background_color = document::types::Color::Index(1);
            tessellate(
                &document::Document::new(),
                Handle::new(123),
                &EntityType::MText(Box::new(text)),
                false,
                [1.0; 4],
                0.0,
                [0.0; 8],
                1.0,
                1.0,
                None,
                None,
                [0.0; 4],
                false,
                Default::default(),
            )
            .into_iter()
            .filter(|wire| !wire.fill_tris.is_empty() && wire.points.is_empty())
            .collect::<Vec<_>>()
        };
        assert!(fills(0x00).is_empty(), "no background");
        let own = fills(0x01);
        assert_eq!(own.len(), 1, "a fill of its own colour");
        assert!(
            own[0].bg_adapt.is_none(),
            "its own colour is not the canvas"
        );
        let window = fills(0x03);
        assert_eq!(window.len(), 1, "a fill of the window's colour");
        assert!(
            window[0]
                .bg_adapt
                .as_ref()
                .is_some_and(|adapt| adapt.canvas_color),
            "the window's colour follows the canvas"
        );
        assert_eq!(
            fills(0x02).len(),
            0,
            "the window's colour chosen with the mask off must draw no fill"
        );
    }

    #[test]
    fn plain_point_and_line_tessellation_never_allocate_wire_extras() {
        let mut point = document::entities::Point::default();
        point.location = document::types::Vector3::new(10.0, 20.0, 0.0);
        let point_wires = tessellate(
            &document::Document::new(),
            Handle::new(124),
            &EntityType::Point(point),
            false,
            [1.0; 4],
            0.0,
            [0.0; 8],
            1.0,
            1.0,
            None,
            None,
            [0.0; 4],
            false,
            Default::default(),
        );
        assert!(!point_wires.is_empty());
        assert!(point_wires.iter().all(|w| w.geom.extras.is_none()));
        assert!(point_wires.iter().all(|w| w.style.is_none()));
        assert!(point_wires.iter().all(|w| w.node_snap_from_dot));
        assert!(point_wires
            .iter()
            .all(|w| w.points_low.allocated_bytes() == 0));

        let line = document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 5.0, 0.0),
        );
        let line_wires = tessellate(
            &document::Document::new(),
            Handle::new(125),
            &EntityType::Line(line),
            false,
            [1.0; 4],
            0.0,
            [0.0; 8],
            1.0,
            1.0,
            None,
            None,
            [0.0; 4],
            false,
            Default::default(),
        );
        assert!(!line_wires.is_empty());
        assert!(line_wires.iter().all(|w| w.geom.extras.is_none()));
        assert!(line_wires.iter().all(|w| w.style.is_none()));
        assert!(line_wires.iter().all(|w| w.tangent_from_points));
    }
}
