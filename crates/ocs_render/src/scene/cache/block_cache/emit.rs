//! Drawing one wire of a definition into the batches of a placement.

use super::*;

/// Resolve a cached LocalWire's final colour against the current expansion
/// context: selection override first, then ByBlock → insert colour, then the
/// layer-0 rule → insert-layer colour, else the cached colour; finally xref
/// fade. Shared by the stroke, fill, and greeked-text emit paths.
fn resolve_wire_color(lw: &LocalWire, ctx: &ExpandCtx) -> [f32; 4] {
    resolve_color(lw, ctx, lw.color_is_byblock, lw.color_l0)
}

/// [`resolve_wire_color`] for a colour that is ByBlock (`byblock`) or the
/// ByLayer of a layer-0 member (`l0`), whatever the wire's own flags say.
fn resolve_color(lw: &LocalWire, ctx: &ExpandCtx, byblock: bool, l0: bool) -> [f32; 4] {
    let mut color = if ctx.selected {
        WireModel::SELECTED
    } else if byblock {
        ctx.ins_color
    } else if l0 {
        ctx.l0.color
    } else {
        lw.color
    };
    if !ctx.selected {
        color[3] = if lw.transparency_is_byblock {
            ctx.ins_color[3]
        } else if lw.transparency_l0 {
            ctx.l0.color[3]
        } else {
            lw.color[3]
        };
    }
    if ctx.is_xref && !ctx.selected {
        color = xref_fade(color, ctx.bg_color, ctx.display_options);
    }
    // ByBlock and layer-0 colours may already inherit the faded INSERT style.
    // Do not fade those a second time; an explicitly coloured child still
    // needs the current INSERT-layer fade applied here.
    let inherited_color = byblock || l0;
    if !ctx.selected && (lw.layer_locked || (ctx.insert_layer_locked && !inherited_color)) {
        color = layer_lock_fade(color, ctx.bg_color, ctx.display_options);
    }
    color
}

/// The fades `resolve_color` gives a wire's own colour, for a glyph that keeps
/// a colour of its own (an inline `\C` run): XDWGFADECTL in a reference,
/// LAYLOCKFADECTL on a locked layer or under a reference on one.
fn fade_own_glyph_color(color: [f32; 4], lw: &LocalWire, ctx: &ExpandCtx) -> [f32; 4] {
    if ctx.selected {
        return color;
    }
    let mut color = color;
    if ctx.is_xref {
        color = xref_fade(color, ctx.bg_color, ctx.display_options);
    }
    if lw.layer_locked || ctx.insert_layer_locked {
        color = layer_lock_fade(color, ctx.bg_color, ctx.display_options);
    }
    color
}

/// How much an INSERT transform stretches this wire's length.
///
/// A non-uniform INSERT has no single global scale. Weight each segment by its
/// local length, producing the exact factor for a line and a stable
/// path-weighted approximation for a polyline or tessellated curve.
fn transformed_wire_length_scale(lw: &LocalWire, xform: &Transform) -> f32 {
    let mut local_length = 0.0_f64;
    let mut transformed_length = 0.0_f64;
    let mut previous: Option<Vector3> = None;

    for (index, point) in lw.points.iter().enumerate() {
        if !point.iter().all(|v| v.is_finite()) {
            previous = None;
            continue;
        }
        let low = lw.points_low.get(index).copied().unwrap_or([0.0; 3]);
        let current = Vector3::new(
            point[0] as f64 + low[0] as f64,
            point[1] as f64 + low[1] as f64,
            point[2] as f64 + low[2] as f64,
        );
        if let Some(prev) = previous {
            let delta = current - prev;
            let segment_length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z).sqrt();
            if segment_length > 1e-12 {
                let transformed = xform.matrix.transform_direction(delta);
                local_length += segment_length;
                transformed_length += (transformed.x * transformed.x
                    + transformed.y * transformed.y
                    + transformed.z * transformed.z)
                    .sqrt();
            }
        }
        previous = Some(current);
    }

    if local_length > 1e-12 && transformed_length.is_finite() {
        (transformed_length / local_length) as f32
    } else {
        1.0
    }
}

struct TransformedStationData {
    pub(super) values: Vec<f32>,
    pub(super) source_length: f32,
    point_segments: Vec<i32>,
    pieces: Vec<PatternStationPiece>,
}

fn transformed_station_data(
    values: &[f32],
    map: &PatternStationMap,
    plinegen: bool,
    xform: &Transform,
) -> Option<TransformedStationData> {
    if values.len() != map.point_segments.len() || map.pieces.is_empty() {
        return None;
    }

    let mut pieces = Vec::with_capacity(map.pieces.len());
    let mut global = 0.0_f32;
    let mut local = 0.0_f32;
    let mut current_segment = None;
    for piece in &map.pieces {
        if current_segment != Some(piece.source_segment) {
            current_segment = Some(piece.source_segment);
            local = 0.0;
        }
        let vector = Vector3::new(
            piece.vector[0] as f64,
            piece.vector[1] as f64,
            piece.vector[2] as f64,
        );
        let mapped = xform.matrix.transform_direction(vector);
        let chord = vector.length();
        let mapped_chord = mapped.length();
        let original_length = (piece.source_distances[1] - piece.source_distances[0]).abs();
        let length = if chord > 1e-12 && mapped_chord.is_finite() {
            original_length * (mapped_chord / chord) as f32
        } else {
            original_length
        };
        pieces.push(PatternStationPiece {
            source_segment: piece.source_segment,
            source_distances: [global, global + length],
            segment_distances: [local, local + length],
            vector: [mapped.x as f32, mapped.y as f32, mapped.z as f32],
        });
        global += length;
        local += length;
    }

    let fallback_scale = map
        .pieces
        .last()
        .map(|piece| piece.source_distances[1])
        .filter(|length| length.abs() > 1e-12)
        .map_or(1.0, |length| global / length);
    let mapped_values = values
        .iter()
        .zip(&map.point_segments)
        .map(|(&value, &segment)| {
            if segment < 0 {
                return 0.0;
            }
            let segment = segment as u32;
            let range = |piece: &PatternStationPiece| {
                if plinegen {
                    piece.source_distances
                } else {
                    piece.segment_distances
                }
            };
            let distance_to = |piece: &PatternStationPiece| {
                let [start, end] = range(piece);
                if value < start {
                    start - value
                } else if value > end {
                    value - end
                } else {
                    0.0
                }
            };
            let Some((old_piece, new_piece)) = map
                .pieces
                .iter()
                .zip(&pieces)
                .filter(|(piece, _)| piece.source_segment == segment)
                .min_by(|(a, _), (b, _)| distance_to(a).total_cmp(&distance_to(b)))
            else {
                return value * fallback_scale;
            };
            let old = range(old_piece);
            let new = range(new_piece);
            let span = old[1] - old[0];
            let t = if span.abs() > 1e-12 {
                ((value - old[0]) / span).clamp(0.0, 1.0)
            } else {
                0.0
            };
            new[0] + (new[1] - new[0]) * t
        })
        .collect();

    Some(TransformedStationData {
        values: mapped_values,
        source_length: global,
        point_segments: map.point_segments.clone(),
        pieces,
    })
}

fn transformed_point_marker(marker: PointMarker, xform: &Transform) -> (PointMarker, f64) {
    let origin = xform.apply(Vector3::new(
        marker.origin.x,
        marker.origin.y,
        marker.origin.z,
    ));
    let map_direction = |direction: glam::DVec3| {
        let mapped =
            xform
                .matrix
                .transform_direction(Vector3::new(direction.x, direction.y, direction.z));
        KernelVec3::new(mapped.x, mapped.y, mapped.z)
    };
    let mapped_normal = map_direction(marker.normal);
    let normal_scale = mapped_normal.length().max(f64::MIN_POSITIVE);
    let normal = mapped_normal.normalize().unwrap_or(KernelVec3::Z);
    let mapped_x = map_direction(marker.axis_x);
    let axis_x = (mapped_x - normal * mapped_x.dot(normal))
        .normalize()
        .unwrap_or(KernelVec3::X);
    let mapped_y = map_direction(marker.axis_y);
    let axis_y = (mapped_y - normal * mapped_y.dot(normal) - axis_x * mapped_y.dot(axis_x))
        .normalize()
        .or_else(|| normal.cross(axis_x).normalize())
        .unwrap_or(KernelVec3::Y);
    (
        PointMarker {
            origin: glam::DVec3::new(origin.x, origin.y, origin.z),
            normal: glam::DVec3::from_array(normal.to_array()),
            axis_x: glam::DVec3::from_array(axis_x.to_array()),
            axis_y: glam::DVec3::from_array(axis_y.to_array()),
            viewport_percent: marker.viewport_percent,
        },
        normal_scale,
    )
}

fn transformed_marker_point(
    point: KernelVec3,
    source: PointMarker,
    target: PointMarker,
    axial_scale: f64,
) -> KernelVec3 {
    let source_origin = KernelVec3::from(source.origin.to_array());
    let source_normal = KernelVec3::from(source.normal.to_array())
        .normalize()
        .unwrap_or(KernelVec3::Z);
    let delta = point - source_origin;
    let axial = delta.dot(source_normal);
    let source_plane = KernelPlane::from_axes(
        source.origin.to_array(),
        source.axis_x.to_array(),
        source.axis_y.to_array(),
    );
    let uv = source_plane
        .project_vector((delta - source_normal * axial).to_array())
        .unwrap_or([0.0; 2]);
    let target_plane = KernelPlane::from_axes(
        target.origin.to_array(),
        target.axis_x.to_array(),
        target.axis_y.to_array(),
    );
    KernelVec3::from(target_plane.point_at(uv))
        + KernelVec3::from(target.normal.to_array()) * axial * axial_scale
}

/// Draw a block child with a complex linetype: walk its drawing-space path, so
/// the block's scale stretches the path and never the pattern. The child's own
/// wire stays as hidden reference geometry, which keeps its snaps and tangents.
fn emit_complex_walk(
    lw: &LocalWire,
    linetype: &crate::catalog::linetypes::ComplexLt,
    accum_xform: &Transform,
    ctx: &ExpandCtx,
    out: &mut Batches,
    d_range: (f32, f32),
) {
    let Some((path, closure, band, mut plain)) =
        emit_path_reference(lw, accum_xform, ctx, out, d_range)
    else {
        return;
    };
    let identity = Transform::identity();
    plain.follows_scale = true;

    // Glyphs carry this wire's colour, which `emit_wire` reads as "the base
    // colour": they follow a ByBlock or layer-0 colour like the strokes do.
    let walked = crate::scene::convert::tess::walk_complex_linetype(
        "",
        &path,
        linetype,
        (lw.complex_lt_scale * ctx.complex_lt_anno * ctx.pslt_factor).max(1e-4),
        closure,
        lw.color,
        false,
        lw.line_weight_px,
        band.as_deref(),
    );
    let Some(walked) = walked else {
        // Nothing to walk (pattern blow-up guard): the whole path, solid.
        set_path_points(&mut plain, &path, band.as_deref());
        emit_wire(&plain, &identity, ctx, out, d_range, None);
        return;
    };
    for wire in walked {
        let mut piece = plain.clone();
        let geom = std::sync::Arc::unwrap_or_clone(wire.geom);
        let extras = geom.extras.map(|e| *e).unwrap_or_default();
        piece.points = geom.points.into_vec();
        piece.points_low = geom.points_low.into_dense();
        piece.world_width = wire.world_width;
        piece.taper_widths = extras.taper_widths;
        let mut details = piece.details.take().map(|details| *details)
            .unwrap_or(LocalWireDetails::EMPTY);
        details.text_verts = extras.text_verts;
        details.searchable_text = extras.searchable_text;
        piece.details = details.into_optional();
        emit_wire(&piece, &identity, ctx, out, d_range, None);
    }
}

/// Draw a polyline with arcs, whose wires are separate, as one path under the
/// dash pattern it inherits.
fn emit_inherited_dash_path(
    lw: &LocalWire,
    pattern_length: f32,
    pattern: [f32; 8],
    accum_xform: &Transform,
    ctx: &ExpandCtx,
    out: &mut Batches,
    d_range: (f32, f32),
) {
    let Some((path, closure, band, mut piece)) =
        emit_path_reference(lw, accum_xform, ctx, out, d_range)
    else {
        return;
    };
    set_path_points(&mut piece, &path, band.as_deref());
    piece.pattern_length = pattern_length;
    piece.pattern = pattern;
    piece.plinegen = !path.iter().any(|p| p[0].is_nan());
    piece.dash_closure = closure;
    emit_wire(&piece, &Transform::identity(), ctx, out, d_range, None);
}

fn set_path_points(wire: &mut LocalWire, path: &[[f64; 3]], band: Option<&[f32]>) {
    (wire.world_width, wire.taper_widths) =
        crate::scene::text::complex_lt::band_widths(band.unwrap_or_default());
    let (points, points_low): (Vec<_>, Vec<_>) = path
        .iter()
        .map(|p| {
            if p[0].is_nan() {
                return ([f32::NAN; 3], [0.0; 3]);
            }
            let (hx, lx) = WireModel::split_ds(p[0]);
            let (hy, ly) = WireModel::split_ds(p[1]);
            let (hz, lz) = WireModel::split_ds(p[2]);
            ([hx, hy, hz], [lx, ly, lz])
        })
        .unzip();
    wire.points = points;
    wire.points_low = points_low;
}

/// The path a complex linetype walks, its dashes, its band widths and an empty
/// wire of its style.
type PathReference = (Vec<[f64; 3]>, DashClosure, Option<Vec<f32>>, LocalWire);

/// Keep a walked child's own wire as hidden reference geometry. When this wire
/// is the one that walks, gives the drawing-space path, how the pattern closes
/// around it, its band widths at drawing scale, and an empty wire of the child's
/// style to draw it with.
fn emit_path_reference(
    lw: &LocalWire,
    accum_xform: &Transform,
    ctx: &ExpandCtx,
    out: &mut Batches,
    d_range: (f32, f32),
) -> Option<PathReference> {
    let mut plain = lw.clone();
    plain.complex_walk = ComplexWalk::None;
    plain.own_complex = None;
    plain.lt_is_byblock = false;
    plain.lt_l0 = false;
    plain.pattern_length = 0.0;
    plain.pattern = [0.0; 8];
    plain.pattern_stations.clear();
    plain.plinegen = false;
    plain.dash_closure = DashClosure::Open;

    let mut reference = plain.clone();
    reference.snap_only = true;
    reference.plot_visible = false;
    emit_wire(&reference, accum_xform, ctx, out, d_range, None);

    let to_world = |x: f64, y: f64, z: f64| {
        let point = accum_xform.apply(Vector3::new(x, y, z));
        [point.x, point.y, point.z]
    };
    let (path, closure, band): (Vec<[f64; 3]>, DashClosure, Option<Vec<f32>>) =
        match &lw.complex_walk {
            ComplexWalk::None | ComplexWalk::Covered => return None,
            ComplexWalk::Path(path, closure, band) => (
                path.iter()
                    .map(|p| {
                        if p[0].is_nan() {
                            [f64::NAN; 3]
                        } else {
                            to_world(p[0], p[1], p[2])
                        }
                    })
                    .collect(),
                *closure,
                band.as_ref().map(|band| {
                    let scale = band_scale(accum_xform);
                    band.iter().map(|width| width * scale).collect()
                }),
            ),
            ComplexWalk::Points => (
                lw.points
                    .iter()
                    .enumerate()
                    .map(|(index, p)| {
                        if p[0].is_nan() {
                            return [f64::NAN; 3];
                        }
                        let low = lw.points_low.get(index).copied().unwrap_or([0.0; 3]);
                        to_world(
                            p[0] as f64 + low[0] as f64,
                            p[1] as f64 + low[1] as f64,
                            p[2] as f64 + low[2] as f64,
                        )
                    })
                    .collect(),
                lw.dash_closure,
                None,
            ),
        };

    // Everything here is already in drawing space and takes no further pattern.
    plain.world_width = 0.0;
    plain.taper_widths = Vec::new();
    plain.points = Vec::new();
    plain.points_low = Vec::new();
    plain.key_vertices = Vec::new();
    plain.snap_pts = Vec::new();
    plain.tangent_geoms = Vec::new();
    if let Some(mut details) = plain.details.take() {
        details.pick_tris = Vec::new();
        details.pick_tris_low = Vec::new();
        details.searchable_text = Vec::new();
        plain.details = (*details).into_optional();
    }
    Some((path, closure, band, plain))
}

/// A wide polyline's band width is baked in block-local units; this scales it by
/// the insert transform so the shader band matches the scaled geometry. The
/// average of the X and Y axis image lengths is exact for a uniform insert and a
/// sensible mean for a non-uniform one (the band carries one width).
fn band_scale(accum_xform: &Transform) -> f32 {
    let o = accum_xform.apply(Vector3::new(0.0, 0.0, 0.0));
    let ax = accum_xform.apply(Vector3::new(1.0, 0.0, 0.0));
    let ay = accum_xform.apply(Vector3::new(0.0, 1.0, 0.0));
    let sx = ((ax.x - o.x).powi(2) + (ax.y - o.y).powi(2) + (ax.z - o.z).powi(2)).sqrt();
    let sy = ((ay.x - o.x).powi(2) + (ay.y - o.y).powi(2) + (ay.z - o.z).powi(2)).sqrt();
    ((sx + sy) * 0.5) as f32
}

/// How an insert that does not keep shapes widens a wide polyline. A band's
/// edges run beside each segment, so the insert takes them to lines beside the
/// segment's image at the plane's area scale over the segment's length scale:
/// stretched only along a segment its band keeps its width, stretched only
/// across it the band takes the whole scale.
enum DirectionalBand {
    /// Every segment widens by this one factor.
    Uniform(f32),
    /// The segments widen differently. The wire is split at every joint where
    /// the width changes and carries each point's drawn width in
    /// `taper_widths`; `corners` are the drawing-space triangles that close
    /// the outer corner of each turn, which the split leaves unmitred.
    Split {
        wire: Box<LocalWire>,
        corners: Vec<[f64; 3]>,
    },
}

/// The band's own widening under `accum_xform`, or `None` when the insert
/// keeps shapes on the band's plane (any scale with rotation or mirror),
/// where `band_scale` widens every direction alike.
fn directional_band(lw: &LocalWire, accum_xform: &Transform) -> Option<DirectionalBand> {
    use glam::DVec3;
    let count = lw.points.len();
    if lw.world_width <= 0.0
        || lw.point_marker.is_some()
        || !lw.pattern_stations.is_empty()
        || count < 2
    {
        return None;
    }
    let at = |index: usize| -> Option<DVec3> {
        let point = lw.points[index];
        let low = lw.points_low.get(index).copied().unwrap_or([0.0; 3]);
        point[0].is_finite().then(|| {
            DVec3::new(
                point[0] as f64 + low[0] as f64,
                point[1] as f64 + low[1] as f64,
                point[2] as f64 + low[2] as f64,
            )
        })
    };
    let linear = |v: DVec3| {
        let image = accum_xform.apply_rotation(Vector3::new(v.x, v.y, v.z));
        DVec3::new(image.x, image.y, image.z)
    };
    let normal = local_band_normal(lw, &at);
    let u = normal.any_orthonormal_vector();
    let (mu, mv) = (linear(u), linear(normal.cross(u)));
    let plane_image = mu.cross(mv);
    let area = plane_image.length();
    let largest = mu.length().max(mv.length());
    if area <= 1e-12 * largest * largest {
        return None;
    }
    if (mu.length() - mv.length()).abs() <= 1e-9 * largest
        && mu.dot(mv).abs() <= 1e-9 * largest * largest
    {
        return None;
    }

    // Each segment that has a length: where it starts, its direction, and
    // how much the insert widens it.
    let segments: Vec<(usize, DVec3, f64)> = (0..count - 1)
        .filter_map(|index| {
            let direction = (at(index + 1)? - at(index)?).try_normalize()?;
            Some((index, direction, area / linear(direction).length()))
        })
        .collect();
    let first = segments.first()?.2;
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.max(b);
    if segments.iter().all(|&(_, _, factor)| same(factor, first)) {
        return Some(DirectionalBand::Uniform(first as f32));
    }

    // The factor of the segment leaving each point; a zero-length one takes
    // its neighbour's, a NaN break has none.
    let mut factors: Vec<Option<f64>> = vec![None; count - 1];
    for &(index, _, factor) in &segments {
        factors[index] = Some(factor);
    }
    let joined = |index: usize| at(index).is_some() && at(index + 1).is_some();
    for index in 1..count - 1 {
        if factors[index].is_none() && joined(index) {
            factors[index] = factors[index - 1];
        }
    }
    for index in (0..count - 2).rev() {
        if factors[index].is_none() && joined(index) {
            factors[index] = factors[index + 1];
        }
    }

    let local_width = |index: usize| {
        f64::from(
            lw.taper_widths
                .get(index)
                .copied()
                .unwrap_or(lw.world_width),
        )
    };
    let mut wire = lw.clone();
    wire.points = Vec::with_capacity(count * 2);
    wire.points_low = Vec::with_capacity(count * 2);
    wire.taper_widths = Vec::with_capacity(count * 2);
    let push = |wire: &mut LocalWire, point: [f32; 3], low: [f32; 3], width: f64| {
        wire.points.push(point);
        wire.points_low.push(low);
        wire.taper_widths.push(width as f32);
    };
    for index in 0..count {
        let point = lw.points[index];
        if !point[0].is_finite() {
            push(&mut wire, [f32::NAN; 3], [0.0; 3], 0.0);
            continue;
        }
        let low = lw.points_low.get(index).copied().unwrap_or([0.0; 3]);
        let width = local_width(index);
        let arriving = index.checked_sub(1).and_then(|before| factors[before]);
        let leaving = factors.get(index).copied().flatten();
        match (arriving, leaving) {
            (Some(before), Some(after)) if !same(before, after) => {
                push(&mut wire, point, low, width * before);
                push(&mut wire, [f32::NAN; 3], [0.0; 3], 0.0);
                push(&mut wire, point, low, width * after);
            }
            (Some(factor), _) | (None, Some(factor)) => push(&mut wire, point, low, width * factor),
            (None, None) => push(&mut wire, point, low, width * first),
        }
    }

    // A constant band is mitred at its joints; a tapered one meets them
    // square, inside the block and out.
    let corners = if lw.taper_widths.is_empty() {
        turn_corners(lw, &at, &linear, accum_xform, &segments, plane_image / area)
    } else {
        Vec::new()
    };
    Some(DirectionalBand::Split { wire: Box::new(wire), corners })
}

/// The triangles that close the outer corner of each turn of a constant band.
fn turn_corners(
    lw: &LocalWire,
    at: &impl Fn(usize) -> Option<glam::DVec3>,
    linear: &impl Fn(glam::DVec3) -> glam::DVec3,
    accum_xform: &Transform,
    segments: &[(usize, glam::DVec3, f64)],
    world_normal: glam::DVec3,
) -> Vec<[f64; 3]> {
    use glam::DVec3;
    let mut corners = Vec::new();
    let half = 0.5 * f64::from(lw.world_width);
    let same_point = |a: DVec3, b: DVec3| a.distance(b) <= 1e-9 * (1.0 + a.length());
    let mut corner = |arriving: (usize, DVec3, f64), leaving: (usize, DVec3, f64)| {
        let (Some(end), Some(start)) = (at(arriving.0 + 1), at(leaving.0)) else {
            return;
        };
        if !same_point(end, start) {
            return;
        }
        let (e1, e2) = (
            linear(arriving.1).normalize(),
            linear(leaving.1).normalize(),
        );
        let cos = e1.dot(e2);
        let turn = world_normal.dot(e1.cross(e2));
        let half_turn = turn / (1.0 + cos);
        if cos <= -1.0 + 1e-9
            || half_turn.abs() < 1e-9
            || half_turn.abs() > crate::scene::pipeline::wire_gpu::MITER_LIMIT
        {
            return;
        }
        // The outer side is right of a left turn; its two edges meet
        // where the shader's mitre would have put the corner.
        let side = -half_turn.signum();
        let joint = accum_xform.apply(Vector3::new(end.x, end.y, end.z));
        let joint = DVec3::new(joint.x, joint.y, joint.z);
        let a = joint + world_normal.cross(e1) * (side * half * arriving.2);
        let b = joint + world_normal.cross(e2) * (side * half * leaving.2);
        let tip = a + e1 * (world_normal.dot((b - a).cross(e2)) / turn);
        for vertex in [joint, a, tip, joint, tip, b] {
            corners.push(vertex.to_array());
        }
    };
    for pair in segments.windows(2) {
        corner(pair[0], pair[1]);
    }
    if segments.len() > 2 {
        corner(segments[segments.len() - 1], segments[0]);
    }
    corners
}

/// The block-local plane of a band: its arcs' plane, else the plane through
/// its first turn, else the XY plane.
fn local_band_normal(lw: &LocalWire, at: &impl Fn(usize) -> Option<glam::DVec3>) -> glam::DVec3 {
    use glam::DVec3;
    for tangent in &lw.tangent_geoms {
        let normal = match tangent {
            TangentGeom::Arc { axis_x, axis_y, .. }
            | TangentGeom::PlanarCircle { axis_x, axis_y, .. } => {
                DVec3::from_array(*axis_x).cross(DVec3::from_array(*axis_y))
            }
            TangentGeom::PlanarEllipse { normal, .. } => DVec3::from_array(*normal),
            _ => continue,
        };
        if let Some(normal) = normal.try_normalize() {
            return normal;
        }
    }
    let mut points = (0..lw.points.len()).filter_map(at);
    if let Some(origin) = points.next() {
        let mut reference: Option<DVec3> = None;
        for point in points {
            let offset = point - origin;
            match reference {
                None if offset.length() > 0.0 => reference = Some(offset),
                Some(reference) => {
                    let cross = reference.cross(offset);
                    if cross.length() > 1e-9 * reference.length() * offset.length() {
                        if let Some(normal) = cross.try_normalize() {
                            return normal;
                        }
                    }
                }
                None => {}
            }
        }
    }
    DVec3::Z
}

/// A definition wire at one placement: its colour, pattern and widths as that
/// placement gives them.
struct PlacedWire<'a> {
    lw: &'a LocalWire,
    xform: &'a Transform,
    ctx: &'a ExpandCtx<'a>,
    layer: Arc<str>,
    color: [f32; 4],
    aci: u8,
    pat_len: f32,
    pat: [f32; 8],
    lw_px: f32,
    world_width: f32,
    taper_widths: Vec<f32>,
    plot_visible: bool,
    /// The member's own block-local rank.
    depth: f32,
}

impl<'a> PlacedWire<'a> {
    fn new(
        lw: &'a LocalWire,
        accum_xform: &'a Transform,
        ctx: &'a ExpandCtx<'a>,
        d_range: (f32, f32),
    ) -> Self {
        // Resolve final style and occurrence layer against the outer Insert ctx
        // before we hash this child into a batch.
        let effective_layer = if lw.plot_l0 {
            ctx.inherited_layer
                .clone()
                .unwrap_or_else(|| Arc::clone(&lw.source_layer))
        } else {
            Arc::clone(&lw.source_layer)
        };
        let final_color = resolve_wire_color(lw, ctx);
        let final_aci = if lw.color_is_byblock {
            ctx.ins_aci
        } else if lw.color_l0 {
            ctx.l0_aci
        } else {
            lw.aci
        };
        let inherit = |pat_len: f32, pat: [f32; 8]| {
            (
                pat_len * lw.entity_lt_scale,
                pat.map(|value| value * lw.entity_lt_scale),
            )
        };
        let (final_pat_len, final_pat) = if lw.lt_is_byblock {
            inherit(ctx.ins_pat_len, ctx.ins_pat)
        } else if lw.lt_l0 {
            inherit(ctx.l0.pat_len, ctx.l0.pat)
        } else {
            (lw.pattern_length, lw.pattern)
        };
        let final_lw_px = if lw.lw_is_byblock {
            ctx.ins_lw_px
        } else if lw.lw_l0 {
            ctx.l0.lw_px
        } else {
            lw.line_weight_px
        };

        // A taper's per-point widths scale the same way as a constant band.
        let final_world_width = if lw.world_width > 0.0 {
            lw.world_width * band_scale(accum_xform)
        } else if lw.world_width < 0.0 {
            lw.world_width
        } else {
            0.0
        };
        let final_taper_widths: Vec<f32> = if lw.taper_widths.is_empty() {
            Vec::new()
        } else {
            let scale = band_scale(accum_xform);
            lw.taper_widths.iter().map(|width| width * scale).collect()
        };

        // For every way below to put the member out: the analytical one left the
        // reference's layer out, so circles and arcs plotted alone (#6241).
        let plot_visible = ctx.plot_visible && lw.plot_visible && (!lw.plot_l0 || ctx.l0_plottable);

        Self {
            lw,
            xform: accum_xform,
            ctx,
            layer: effective_layer,
            color: final_color,
            aci: final_aci,
            pat_len: final_pat_len,
            pat: final_pat,
            lw_px: final_lw_px,
            world_width: final_world_width,
            taper_widths: final_taper_widths,
            plot_visible,
            depth: d_range.0 + lw.local_rank * d_range.1,
        }
    }

    /// The wire on its own, when it is nothing but curves the GPU draws itself:
    /// `partition_wires` then takes it for the circle or ellipse pipeline, which
    /// draws it exact instead of segmented. `None` for any other wire.
    fn analytical(&self) -> Option<WireModel> {
        let Self { lw, xform: accum_xform, ctx, color: final_color, .. } = *self;
        if lw.tangent_geoms.is_empty()
            || !lw.details().fill_tris.is_empty()
            || !lw.details().pick_tris.is_empty()
            || !lw.details().text_verts.is_empty()
        {
            return None;
        }
        let tangents = lw
            .tangent_geoms
            .iter()
            .map(|tg| transform_tangent(tg, accum_xform))
            .collect::<Option<Vec<TangentGeom>>>()?;
        if !tangents.iter().all(|tangent| {
            matches!(
                tangent,
                TangentGeom::Circle { .. }
                    | TangentGeom::PlanarCircle { .. }
                    | TangentGeom::Arc { .. }
                    | TangentGeom::PlanarEllipse { .. }
            )
        }) {
            return None;
        }
        let contrast_bg = lw.contrast_bg.unwrap_or(ctx.bg_color);
        let color = if lw.canvas_color {
            ctx.bg_color
        } else if lw.preserve_color {
            final_color
        } else {
            crate::scene::view::render::adapt_to_bg(final_color, contrast_bg)
        };
        let bg_adapt: crate::display::wire_model::BgAdapt =
            (lw.canvas_color || !lw.preserve_color).then(|| {
                Box::new(crate::display::wire_model::BgAdaptInputs {
                    raw_color: final_color,
                    text_raw_colors: Vec::new(),
                    contrast_bg: lw.contrast_bg,
                    canvas_color: lw.canvas_color,
                    preserve_color: lw.preserve_color,
                })
            });

        let mut points = Vec::with_capacity(lw.points.len());
        let mut points_low = Vec::with_capacity(lw.points.len());
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (idx, p) in lw.points.iter().enumerate() {
            let pl = lw.points_low.get(idx).copied().unwrap_or([0.0; 3]);
            let ([hx, hy, hz], low) = place_split(accum_xform, *p, pl);
            if hx < min_x {
                min_x = hx;
            }
            if hy < min_y {
                min_y = hy;
            }
            if hx > max_x {
                max_x = hx;
            }
            if hy > max_y {
                max_y = hy;
            }
            points.push([hx, hy, hz]);
            points_low.push(low);
        }
        let aabb = if min_x.is_infinite() {
            WireModel::UNBOUNDED_AABB
        } else {
            [min_x, min_y, max_x, max_y]
        };
        let mut snap_pts = Vec::with_capacity(lw.snap_pts.len());
        for (p, hint) in &lw.snap_pts {
            let v = accum_xform.apply(Vector3::new(p.x, p.y, p.z));
            snap_pts.push((glam::DVec3::new(v.x, v.y, v.z), *hint));
        }
        let key_vertices = placed_key_vertices(lw, accum_xform).collect();

        // A wide or tapered polyline arc keeps its band: the
        // analytical arc pipeline draws both (`circle_gpu`).
        Some(WireModel {
            bg_adapt,
            point_marker: lw.point_marker.clone(),
            world_width: self.world_width,
            display_visible: !lw.snap_only && (!lw.hide_unselected || ctx.selected),
            snap_only: lw.snap_only,
            region_boundary_click: lw.region_boundary_click,
            plot_visible: self.plot_visible,
            dash_closure: lw.dash_closure,
            color,
            selected: ctx.selected,
            line_weight_px: self.lw_px,
            aci: self.aci,
            aabb,
            plinegen: lw.plinegen,
            style: crate::display::wire_model::WireStyle {
                effective_layer: Some(Arc::clone(&self.layer)),
                container_layers: ctx.container_layers.clone(),
                block_member: lw
                    .plot_member
                    .and_then(|h| std::num::NonZeroU64::new(h.value())),
                pattern_length: self.pat_len,
                pattern: self.pat,
                // A fill before it in the block (or in its sort table) is then
                // drawn under it, one after it over it.
                depth_override: Some(self.depth),
                follows_scale: lw.follows_scale,
                ..Default::default()
            }
            .into_optional(),
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: points.into(),
                points_low: points_low.into(),
                key_vertices,
                extras: crate::display::wire_model::WireExtras {
                    snap_pts,
                    tangent_geoms: tangents,
                    taper_widths: self.taper_widths.clone(),
                    ..Default::default()
                }
                .into_optional(),
            }),
            ..Default::default()
        })
    }

    /// Append the wire to the open batch of its style.
    fn batch(self, previous: Option<&LocalWire>, out: &mut Batches) {
        // A band the insert stretches unevenly takes its width from the insert's
        // scale across each segment, not from the mean of its two axes.
        let split;
        let mut placed: PlacedWire<'_> = self;
        let mut band_corners = Vec::new();
        match directional_band(placed.lw, placed.xform) {
            None => {}
            Some(DirectionalBand::Uniform(factor)) => {
                let lw = placed.lw;
                placed.world_width = lw.world_width * factor;
                placed.taper_widths = lw.taper_widths.iter().map(|width| width * factor).collect();
            }
            Some(DirectionalBand::Split { wire, corners }) => {
                band_corners = corners;
                split = *wire;
                placed.world_width = split.taper_widths.iter().copied().fold(0.0, f32::max);
                placed.taper_widths = split.taper_widths.clone();
                placed.lw = &split;
            }
        }
        let PlacedWire { lw, xform: accum_xform, ctx, .. } = placed;
        let stations = PlacedStations::new(lw, accum_xform);
        let final_pat_len = placed.pat_len * ctx.pslt_factor;

        let marker_transform = lw
            .point_marker
            .as_deref()
            .map(|&marker| transformed_point_marker(marker, accum_xform));
        let point_marker = marker_transform.map(|(marker, _)| marker);

        // Band wires take a per-child composed depth: their solid area is what
        // covers siblings, and their width already splits them into their own
        // batches. Text-bearing wires need it too — but as `depth_override`, not
        // baked into vertices: the upload resolves it against the insert's
        // scene-graph entry (depths[insert] + override * half), which is what
        // keeps text interleaved with its sibling wipeout/hatch fills. Without a
        // composed rank the text sits at the bare insert level, an exact tie with
        // every sibling fill, and the later wipeout pass erases it (unselected
        // block text vanished under its wipeout; selecting won only because the
        // xray pass ignores depth). Fill-only wires take the rank as well: an
        // MTEXT background (a dimension's DIMTFILL box) left at the bare insert
        // level sat in front of its own text whenever that text's rank was
        // below zero.
        // Every block member must retain its block-local draw rank, including
        // ordinary thin LINE/LWPOLYLINE wires. Previously these wires had no
        // depth_override, so they were drawn at the INSERT's bare depth while
        // wipeout/hatch fills were positioned at the member rank. COPY and grip
        // moves rebuild instance batches and exposed this mismatch in model,
        // paper-space and PDF output.
        let mut local_depth = Some(placed.depth);

        // Batched wires share one dash distance, which runs on across the NaN
        // joins only for plinegen wires. PLINEGEN is about a wire's own breaks;
        // a member without any (every LINE) must not carry its pattern into the
        // next member, or each line in a block starts mid-dash where the last
        // one stopped (#898). A member with stations keeps its own flag.
        let plinegen = lw.plinegen
            && (stations.present
                || stations.mapped.is_some()
                || lw.points.iter().any(|point| point[0].is_nan()));
        let style = BatchStyle {
            effective_layer: &placed.layer,
            color: placed.color,
            contrast_bg: lw.contrast_bg,
            preserve_color: lw.preserve_color,
            canvas_color: lw.canvas_color,
            pat_len: final_pat_len,
            pat: placed.pat.map(|v| v * ctx.pslt_factor),
            lw_px: placed.lw_px,
            source_length: stations.source_length,
            world_width: placed.world_width,
            point_marker,
            aci: placed.aci,
            plinegen,
            is_fill_only: lw.is_fill_only,
            fill_is_2d_solid: lw.fill_is_2d_solid,
            fill_is_3d: lw.fill_is_3d,
            plot_visible: placed.plot_visible,
            hide_unselected: lw.hide_unselected,
        };
        let mut key = style_key(&style, local_depth);
        key.plot_member = lw.plot_member;
        key.container_layers = ctx.container_layers.clone();
        key.solid_normal = lw.solid_normal.map(|normal| normal.map(f32::to_bits));
        // Never fold reference-only boundaries into a visible geometry batch.
        key.snap_only = lw.snap_only;
        // A closed path is a wire of its own: its pattern fits its whole length.
        let dash_closure = if final_pat_len > 0.0 {
            lw.dash_closure
        } else {
            DashClosure::Open
        };
        key.dash_closure = dash_closure;
        key.region_boundary_click = lw.region_boundary_click;

        // A stroke that follows the one batched just before it, and looks the
        // same here, takes that one's depth and so joins its batch: one wire for
        // a run of lines, where their own ranks would make a wire of each line.
        // Nothing ranks between the two, so nothing can tell the difference.
        if let Some(run) = out.stroke_run.as_ref().filter(|run| {
            previous.is_some_and(|previous| run.wire == std::ptr::from_ref(previous) as usize)
        }) {
            let own = std::mem::replace(&mut key.depth_bits, run.key.depth_bits);
            if key == run.key {
                local_depth = run.depth;
            } else {
                key.depth_bits = own;
            }
        }
        out.stroke_run = is_plain_stroke(lw).then(|| StrokeRun {
            wire: std::ptr::from_ref(lw) as usize,
            key: key.clone(),
            depth: local_depth,
        });

        let alone =
            lw.snap_only || stations.mapped.is_some() || dash_closure != DashClosure::Open;
        let entry = out.open(key, &style, lw, alone);
        entry.plot_member = lw.plot_member;
        entry.container_layers = ctx.container_layers.clone();
        entry.local_depth = local_depth;
        entry.solid_normal = lw.solid_normal;
        entry.snap_only = lw.snap_only;
        entry.dash_closure = dash_closure;
        entry.region_boundary_click = lw.region_boundary_click;
        entry.follows_scale = lw.follows_scale;
        entry.text_halo = !lw.details().text_verts.is_empty() && ctx.cache.text_halos.has(&placed.layer);
        if let Some(data) = &stations.mapped {
            entry.pattern_station_pieces.clone_from(&data.pieces);
        }
        entry.append_points(&placed, &stations, marker_transform);
        entry.append_references(lw, accum_xform);
        entry.append_triangles(lw, accum_xform, &band_corners);
        entry.append_text(&placed);
    }
}

/// How far along itself each point of a placed wire is, for its dashes.
struct PlacedStations {
    present: bool,
    /// The stations measured again, piece by piece, at the placement's scale.
    mapped: Option<TransformedStationData>,
    /// What the wire's own stations are multiplied by without `mapped`.
    scale: f32,
    source_length: f32,
}

impl PlacedStations {
    fn new(lw: &LocalWire, accum_xform: &Transform) -> Self {
        let station_values = pattern_station_values(&lw.pattern_stations, lw.points.len());
        let station_map = decode_pattern_station_map(&lw.pattern_stations, lw.points.len());
        let transformed_stations = station_values.and_then(|(values, _)| {
            station_map
                .as_ref()
                .and_then(|map| transformed_station_data(values, map, lw.plinegen, accum_xform))
        });
        let has_stations = station_values.is_some();
        // The stations measure this wire's own length, which the insert stretches.
        // The dash pattern is not scaled with them: a dash is as long in a scaled
        // block as outside one.
        let station_scale = transformed_stations.as_ref().map_or_else(
            || {
                if has_stations {
                    transformed_wire_length_scale(lw, accum_xform)
                } else {
                    1.0
                }
            },
            |data| {
                station_values.map_or(1.0, |(_, source_length)| {
                    if source_length.abs() > 1e-12 {
                        data.source_length / source_length
                    } else {
                        1.0
                    }
                })
            },
        );
        let source_length = transformed_stations.as_ref().map_or_else(
            || station_values.map_or(0.0, |(_, length)| length * station_scale),
            |data| data.source_length,
        );
        Self {
            present: has_stations,
            mapped: transformed_stations,
            scale: station_scale,
            source_length,
        }
    }
}

/// A block-local point at its placement, split into its high and low halves.
fn place_split(xform: &Transform, point: [f32; 3], low: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let v = xform.apply(Vector3::new(
        point[0] as f64 + low[0] as f64,
        point[1] as f64 + low[1] as f64,
        point[2] as f64 + low[2] as f64,
    ));
    split_point([v.x, v.y, v.z])
}

fn split_point(point: [f64; 3]) -> ([f32; 3], [f32; 3]) {
    let (hx, lx) = WireModel::split_ds(point[0]);
    let (hy, ly) = WireModel::split_ds(point[1]);
    let (hz, lz) = WireModel::split_ds(point[2]);
    ([hx, hy, hz], [lx, ly, lz])
}

fn placed_key_vertices<'a>(
    lw: &'a LocalWire,
    accum_xform: &'a Transform,
) -> impl Iterator<Item = [f64; 3]> + 'a {
    lw.key_vertices.iter().map(move |p| {
        let v = accum_xform.apply(Vector3::new(p[0], p[1], p[2]));
        [v.x, v.y, v.z]
    })
}

impl Batches {
    /// The open batch of a style, for `lw` to join. `alone` when it shares a
    /// batch with nothing before it.
    fn open(
        &mut self,
        key: StyleKey,
        style: &BatchStyle<'_>,
        lw: &LocalWire,
        alone: bool,
    ) -> &mut BatchEntry {
        // Keep snap-only edges separate: concatenating key_vertices across
        // disconnected boundaries would invent midpoint references between them.
        let (by_style, closed_batches) = if lw.follows_scale {
            (&mut self.walks, &mut self.walks_closed)
        } else {
            (&mut self.by_style, &mut self.closed)
        };
        if alone {
            if let Some(closed) = by_style.remove(&key) {
                closed_batches.push(closed);
            }
        }

        // If the open batch for this style would exceed wgpu's per-buffer limit
        // after appending this wire, finalize it now and start a fresh batch.
        if let Some(existing) = by_style.get(&key) {
            if existing.points.len() + lw.points.len() + 1 > MAX_POINTS_PER_BATCH {
                if let Some(closed) = by_style.remove(&key) {
                    closed_batches.push(closed);
                }
            }
        }
        by_style.entry(key).or_insert_with(|| {
            let mut batch = BatchEntry::new(style);
            // A style and draw depth often belong to a single member. Starting
            // with that member's lengths avoids four tangent slots for one arc
            // and repeated growth of long paths in every resident view. Later
            // members can still grow the batch geometrically.
            batch.points.reserve_exact(lw.points.len());
            batch.points_low.reserve_exact(lw.points.len());
            batch.key_vertices.reserve_exact(lw.key_vertices.len());
            batch.snap_pts.reserve_exact(lw.snap_pts.len());
            batch.tangent_geoms.reserve_exact(lw.tangent_geoms.len());
            batch
        })
    }
}

impl BatchEntry {
    fn append_points(
        &mut self,
        placed: &PlacedWire<'_>,
        stations: &PlacedStations,
        marker_transform: Option<(PointMarker, f64)>,
    ) {
        let entry = self;
        let PlacedWire { lw, xform: accum_xform, .. } = *placed;
        if lw.points.is_empty() {
            return;
        }
        let transformed_stations = &stations.mapped;
        // NaN separator between previously-appended geometry and this wire so the
        // GPU shader treats them as disconnected polylines within one buffer.
        let needs_sep =
            !entry.points.is_empty() && !entry.points.last().map(|p| p[0].is_nan()).unwrap_or(false);

        // Once a member tapers, the batch carries a width per point: back-fill
        // the members already in it with their constant band.
        let tapered = !placed.taper_widths.is_empty() || !entry.taper_widths.is_empty();
        if tapered {
            let fill = entry.world_width;
            entry.taper_widths.resize(entry.points.len(), fill);
        }
        if needs_sep {
            entry.points.push([f32::NAN; 3]);
            entry.points_low.push([0.0; 3]);
            if tapered {
                entry.taper_widths.push(0.0);
            }
            if stations.present {
                entry.pattern_stations.push(0.0);
            }
            if transformed_stations.is_some() {
                entry.pattern_station_segments.push(-1);
            }
        }
        // Iterate paired with the matching low residual so the GPU keeps
        // sub-f32 precision once the INSERT transform lands the wire in
        // world space at UTM-scale coordinates.
        for (idx, p) in lw.points.iter().enumerate() {
            let station = transformed_stations
                .as_ref()
                .map(|data| data.values[idx])
                .or_else(|| {
                    stations.present.then(|| lw.pattern_stations[idx] * stations.scale)
                });
            let station_segment = transformed_stations
                .as_ref()
                .map(|data| data.point_segments[idx]);
            if tapered {
                let constant = if p[0].is_nan() {
                    0.0
                } else {
                    placed.world_width
                };
                let width = placed.taper_widths.get(idx).copied().unwrap_or(constant);
                entry.taper_widths.push(width);
            }
            if p[0].is_nan() {
                entry.points.push([f32::NAN; 3]);
                entry.points_low.push([0.0; 3]);
                if let Some(station) = station {
                    entry.pattern_stations.push(station);
                }
                if let Some(segment) = station_segment {
                    entry.pattern_station_segments.push(segment);
                }
                continue;
            }
            let pl = lw.points_low.get(idx).copied().unwrap_or([0.0; 3]);
            // Reconstruct the f64 source from (high, low) before applying the
            // insert transform — otherwise the low half is silently dropped.
            let source = KernelVec3::new(
                p[0] as f64 + pl[0] as f64,
                p[1] as f64 + pl[1] as f64,
                p[2] as f64 + pl[2] as f64,
            );
            let mapped = if let (Some(source_marker), Some((target_marker, axial_scale))) =
                (lw.point_marker.as_deref().copied(), marker_transform)
            {
                transformed_marker_point(source, source_marker, target_marker, axial_scale)
            } else {
                let point = accum_xform.apply(Vector3::new(source.x, source.y, source.z));
                KernelVec3::new(point.x, point.y, point.z)
            };
            let v = Vector3::new(mapped.x, mapped.y, mapped.z);
            let qx = (v.x) as f32;
            let qy = (v.y) as f32;
            let qz = (v.z) as f32;
            let qx_l = ((v.x) - qx as f64) as f32;
            let qy_l = ((v.y) - qy as f64) as f32;
            let qz_l = ((v.z) - qz as f64) as f32;
            let q = [qx, qy, qz];
            if qx < entry.min_x {
                entry.min_x = qx;
            }
            if qy < entry.min_y {
                entry.min_y = qy;
            }
            if qx > entry.max_x {
                entry.max_x = qx;
            }
            if qy > entry.max_y {
                entry.max_y = qy;
            }
            entry.points.push(q);
            entry.points_low.push([qx_l, qy_l, qz_l]);
            if let Some(station) = station {
                entry.pattern_stations.push(station);
            }
            if let Some(segment) = station_segment {
                entry.pattern_station_segments.push(segment);
            }
        }
    }

    fn append_references(&mut self, lw: &LocalWire, accum_xform: &Transform) {
        let entry = self;
        entry.key_vertices.extend(placed_key_vertices(lw, accum_xform));
        for (p, hint) in &lw.snap_pts {
            let v = accum_xform.apply(Vector3::new(p.x, p.y, p.z));
            entry
                .snap_pts
                .push((glam::DVec3::new(v.x, v.y, v.z), *hint));
            // A solid's shell wire has only snaps: they bound it.
            if lw.points.is_empty() {
                entry.min_x = entry.min_x.min(v.x as f32);
                entry.min_y = entry.min_y.min(v.y as f32);
                entry.max_x = entry.max_x.max(v.x as f32);
                entry.max_y = entry.max_y.max(v.y as f32);
            }
        }
        for tg in &lw.tangent_geoms {
            if let Some(tangent) = transform_tangent(tg, accum_xform) {
                entry.tangent_geoms.push(tangent);
            }
        }
    }

    fn append_triangles(
        &mut self,
        lw: &LocalWire,
        accum_xform: &Transform,
        band_corners: &[[f64; 3]],
    ) {
        let entry = self;
        // Per the WireModel contract an empty `fill_tris_low` means "all-zero low
        // half" (e.g. a Leader / dimension arrowhead fill, which the tessellator
        // emits without a low half). Only a *partially* populated low half is a
        // real bug — keep the tripwire for that, but permit the empty case so debug
        // builds don't panic on legitimate geometry.
        debug_assert!(
            lw.details().fill_tris_low.is_empty() || lw.details().fill_tris.len() == lw.details().fill_tris_low.len(),
            "fill_tris_low must be empty or the same length as fill_tris (got {} vs {})",
            lw.details().fill_tris.len(),
            lw.details().fill_tris_low.len(),
        );
        for (idx, p) in lw.details().fill_tris.iter().enumerate() {
            // Empty/short fill_tris_low means "no low half" (all-zero), per the
            // WireModel contract — same panic-safe access the other fill consumers
            // use (face3d_gpu, xclip). A Leader with a filled arrowhead nested in a
            // block reaches here with populated fill_tris but empty fill_tris_low;
            // a raw `[idx]` would panic in release (bounds checks are not gated by
            // debug-assertions). The debug_assert above stays as a tripwire.
            let pl = lw.details().fill_tris_low.get(idx).copied().unwrap_or([0.0; 3]);
            let (high, low) = place_split(accum_xform, *p, pl);
            entry.fill_tris.push(high);
            entry.fill_tris_low.push(low);
        }
        // A band split at its joints has its turns' outer corners closed here,
        // already in drawing space.
        for corner in band_corners {
            let (high, low) = split_point(*corner);
            entry.fill_tris.push(high);
            entry.fill_tris_low.push(low);
        }
        // Thickness walls: same reconstruct → transform → re-split as the fills
        // above, so a block child's wall tracks the insert's placement and scale.
        debug_assert!(
            lw.details().pick_tris_low.is_empty() || lw.details().pick_tris.len() == lw.details().pick_tris_low.len(),
            "pick_tris_low must be empty or the same length as pick_tris (got {} vs {})",
            lw.details().pick_tris.len(),
            lw.details().pick_tris_low.len(),
        );
        for (idx, p) in lw.details().pick_tris.iter().enumerate() {
            let pl = lw.details().pick_tris_low.get(idx).copied().unwrap_or([0.0; 3]);
            let (high, low) = place_split(accum_xform, *p, pl);
            entry.pick_tris.push(high);
            entry.pick_tris_low.push(low);
        }
    }

    fn append_text(&mut self, placed: &PlacedWire<'_>) {
        let entry = self;
        let PlacedWire { lw, xform: accum_xform, ctx, color: final_color, .. } = *placed;
        // SDF glyph quads: reconstruct each block-local f64 position, apply the
        // insert transform, re-split — same path as points/fills so block-instance
        // text lands at the right world place and scale. Colour resolves to the
        // batch's final colour (ByBlock / layer-0 block text follows the insert).
        // Glyphs of a layer-0 member's `\C256;` runs take the colour layer 0
        // inherits here, as the member's own ByLayer colour would.
        let by_layer_color =
            (!lw.details().text_by_layer.is_empty()).then(|| resolve_color(lw, ctx, false, true));
        for (index, tv) in lw.details().text_verts.iter().enumerate() {
            let ([hx, hy, hz], pos_low) = place_split(accum_xform, tv.pos, tv.pos_low);
            // Grow the batch AABB by the glyph extent so a text-only block wire
            // (no points) still finalizes to a bounded pick box.
            if hx < entry.min_x {
                entry.min_x = hx;
            }
            if hy < entry.min_y {
                entry.min_y = hy;
            }
            if hx > entry.max_x {
                entry.max_x = hx;
            }
            if hy > entry.max_y {
                entry.max_y = hy;
            }
            // Base glyphs inherit the resolved (ByBlock / layer-0) colour; a glyph
            // carrying an inline `\C` / `\c` override — colour differs from the
            // wire's base — keeps it, so block-nested colour-split MTEXT stays
            // multi-colour. Per-vertex analogue of PR #301's wire-level gate.
            let by_layer =
                by_layer_color.filter(|_| lw.details().text_by_layer.iter().any(|run| run.contains(&index)));
            let rgb = if let Some(color) = by_layer {
                [color[0], color[1], color[2]]
            } else if [tv.color[0], tv.color[1], tv.color[2]] == [lw.color[0], lw.color[1], lw.color[2]]
            {
                [final_color[0], final_color[1], final_color[2]]
            } else {
                // Its own colour, faded as the base colour is: a run of a
                // reference or on a locked layer fades with the rest of it.
                let color = fade_own_glyph_color(tv.color, lw, ctx);
                [color[0], color[1], color[2]]
            };
            entry
                .text_verts
                .push(crate::scene::pipeline::text_gpu::TextVertex {
                    pos: [hx, hy, hz],
                    pos_low,
                    uv: tv.uv,
                    color: [rgb[0], rgb[1], rgb[2], final_color[3]],
                    draw_depth: tv.draw_depth,
                    pen: tv.pen,
                    bg_rule: 0.0,
                });
        }
        // Searchable runs follow the same insert transform as the outlines, an
        // uneven scale, a mirroring and a turn included.
        if !lw.details().searchable_text.is_empty() {
            let base_len = entry.searchable_text.len();
            entry
                .searchable_text
                .extend(lw.details().searchable_text.iter().cloned());
            crate::display::wire_model::map_searchable_runs(
                &mut entry.searchable_text[base_len..],
                &|p| {
                    let v = accum_xform.apply(Vector3::new(p[0], p[1], p[2]));
                    [v.x, v.y, v.z]
                },
            );
            for run in &mut entry.searchable_text[base_len..] {
                run.color = final_color;
            }
        }
    }
}

pub(super) fn emit_wire(
    lw: &LocalWire,
    accum_xform: &Transform,
    ctx: &ExpandCtx,
    out: &mut Batches,
    d_range: (f32, f32),
    // The definition wire before this one, when this one is marked as
    // following it (`LocalWire::follows_previous_stroke`).
    previous: Option<&LocalWire>,
) {
    if lw.points.is_empty()
        && lw.details().fill_tris.is_empty()
        && lw.details().text_verts.is_empty()
        && lw.details().pick_tris.is_empty()
        && lw.snap_pts.is_empty()
    {
        return;
    }
    // A member on layer 0 shows on the layer of the reference that places it;
    // that layer being off hides it, and only it.
    if lw.plot_l0 && ctx.l0.off {
        return;
    }

    if !matches!(lw.complex_walk, ComplexWalk::None) {
        let complex = if lw.lt_is_byblock {
            ctx.ins_complex.as_ref()
        } else if lw.lt_l0 {
            ctx.l0_complex.as_ref()
        } else {
            lw.own_complex.as_ref()
        };
        if let Some(complex) = complex {
            let linetype = &complex.linetype;
            emit_complex_walk(lw, linetype, accum_xform, ctx, out, d_range);
            return;
        }
        if matches!(
            lw.complex_walk,
            ComplexWalk::Path(..) | ComplexWalk::Covered
        ) && (lw.lt_is_byblock || lw.lt_l0)
        {
            let (pat_len, pat) = if lw.lt_is_byblock {
                (ctx.ins_pat_len, ctx.ins_pat)
            } else {
                (ctx.l0.pat_len, ctx.l0.pat)
            };
            if pat_len > 0.0 {
                let pat_len = pat_len * lw.entity_lt_scale;
                let pat = pat.map(|value| value * lw.entity_lt_scale);
                emit_inherited_dash_path(lw, pat_len, pat, accum_xform, ctx, out, d_range);
                return;
            }
        }
    }
    // The rest of the reference is at hand already.
    if ctx.walks_only && !lw.follows_scale {
        return;
    }

    let placed = PlacedWire::new(lw, accum_xform, ctx, d_range);
    if let Some(curve) = placed.analytical() {
        out.extra_wires.push(curve);
        return;
    }
    placed.batch(previous, out);
}

pub(super) fn transform_tangent(tg: &TangentGeom, t: &Transform) -> Option<TangentGeom> {
    match tg {
        TangentGeom::Line { p1, p2 } => {
            let q1 = t.apply(Vector3::new(p1[0] as f64, p1[1] as f64, p1[2] as f64));
            let q2 = t.apply(Vector3::new(p2[0] as f64, p2[1] as f64, p2[2] as f64));
            Some(TangentGeom::Line {
                p1: [(q1.x) as f32, (q1.y) as f32, (q1.z) as f32],
                p2: [(q2.x) as f32, (q2.y) as f32, (q2.z) as f32],
            })
        }
        TangentGeom::Circle { center, radius } => {
            let c = t.apply(Vector3::new(
                center[0] as f64,
                center[1] as f64,
                center[2] as f64,
            ));
            let m = &t.matrix.m;
            let sx = (m[0][0] * m[0][0] + m[0][1] * m[0][1] + m[0][2] * m[0][2]).sqrt();
            let sy = (m[1][0] * m[1][0] + m[1][1] * m[1][1] + m[1][2] * m[1][2]).sqrt();
            let s = ((sx + sy) * 0.5) as f32;
            Some(TangentGeom::Circle {
                center: [(c.x) as f32, (c.y) as f32, (c.z) as f32],
                radius: radius * s,
            })
        }
        TangentGeom::Arc {
            center,
            axis_x,
            axis_y,
            radius,
            start_angle,
            end_angle,
        } => {
            let c = t.apply(Vector3::new(center[0], center[1], center[2]));
            let x = t.apply_rotation(Vector3::new(axis_x[0], axis_x[1], axis_x[2]));
            let y = t.apply_rotation(Vector3::new(axis_y[0], axis_y[1], axis_y[2]));
            let sx = x.length();
            let sy = y.length();
            let scale = sx.max(sy);
            if !scale.is_finite() || scale <= 1.0e-12 || (sx - sy).abs() > scale * 1.0e-9 {
                return None;
            }
            let x = x / sx;
            let y = y / sy;
            if x.dot(&y).abs() > 1.0e-9 {
                return None;
            }
            Some(TangentGeom::Arc {
                center: [c.x, c.y, c.z],
                axis_x: [x.x, x.y, x.z],
                axis_y: [y.x, y.y, y.z],
                radius: radius * ((sx + sy) * 0.5),
                start_angle: *start_angle,
                end_angle: *end_angle,
            })
        }
        TangentGeom::PlanarCircle {
            center,
            axis_x,
            axis_y,
            radius,
        } => {
            let c = t.apply(Vector3::new(center[0], center[1], center[2]));
            let x = t.apply_rotation(Vector3::new(axis_x[0], axis_x[1], axis_x[2]));
            let y = t.apply_rotation(Vector3::new(axis_y[0], axis_y[1], axis_y[2]));
            let sx = x.length();
            let sy = y.length();
            let scale = sx.max(sy);
            if !scale.is_finite() || scale <= 1.0e-12 || (sx - sy).abs() > scale * 1.0e-9 {
                return None;
            }
            let x = x / sx;
            let y = y / sy;
            if x.dot(&y).abs() > 1.0e-9 {
                return None;
            }
            Some(TangentGeom::PlanarCircle {
                center: [c.x, c.y, c.z],
                axis_x: [x.x, x.y, x.z],
                axis_y: [y.x, y.y, y.z],
                radius: radius * ((sx + sy) * 0.5),
            })
        }
        TangentGeom::PlanarEllipse {
            center,
            major_axis,
            normal,
            minor_axis_ratio,
            start_param,
            end_param,
        } => {
            let (c, m, n, ratio, s, e) = crate::entities::transform::transform_ellipse_geometry(
                Vector3::new(center[0], center[1], center[2]),
                Vector3::new(major_axis[0], major_axis[1], major_axis[2]),
                Vector3::new(normal[0], normal[1], normal[2]),
                *minor_axis_ratio,
                *start_param,
                *end_param,
                t,
            )?;
            Some(TangentGeom::PlanarEllipse {
                center: [c.x, c.y, c.z],
                major_axis: [m.x, m.y, m.z],
                normal: [n.x, n.y, n.z],
                minor_axis_ratio: ratio,
                start_param: s,
                end_param: e,
            })
        }
    }
}
