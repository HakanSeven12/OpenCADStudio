//! The wires of a 2-D polyline: its width band, its arcs apart from its straight
//! segments, and the joints between them.

use super::*;
use crate::display::wire_model::{PointMarker, WireExtras, WireGeom, WireStyle};

pub(super) fn polyline_segment_widths(entity: &EntityType) -> Vec<(f32, f32)> {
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
pub(super) fn polyline_walks_one_dash_path(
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
pub(super) fn polyline3d_dash_runs(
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

/// A 2-D polyline as the wires of its bands take it.
pub(super) struct BandPath<'a> {
    pub(super) tangent_geoms: &'a [TangentGeom],
    pub(super) key_vertices: &'a [[f64; 3]],
    /// Start and end width of each segment.
    pub(super) seg_widths: &'a [(f32, f32)],
    /// The width of a segment `seg_widths` does not hold.
    pub(super) world_width: f32,
}

/// How the bands of a polyline are drawn.
pub(super) struct BandPen<'a> {
    pub(super) name: &'a str,
    pub(super) color: [f32; 4],
    pub(super) selected: bool,
    pub(super) pattern_length: f32,
    pub(super) pattern: [f32; 8],
    pub(super) line_weight_px: f32,
    pub(super) plinegen: bool,
}

/// What the polyline as a whole carries, on one of its wires only.
#[derive(Default)]
pub(super) struct BandMarks {
    pub(super) snap_pts: Vec<(glam::DVec3, SnapHint)>,
    pub(super) point_marker: Option<PointMarker>,
    pub(super) pick_tris: Vec<[f32; 3]>,
    pub(super) pick_tris_low: Vec<[f32; 3]>,
}

/// Batch constant-width arcs by `(is_analytic, width_bits)` so a polyline
/// with hundreds of bulged segments stays 1-2 WireModels instead of one per
/// segment, while tapered arcs keep individual per-vertex `taper_widths`
/// and non-analytical arcs (huge radius / ultra-flat sweep) fall back to
/// `wire.wgsl` without dragging normal arcs off `circle_gpu`.
struct ArcBatch {
    is_analytic: bool,
    width_bits: u32,
    world_width: f32,
    points: Vec<[f32; 3]>,
    points_low: Vec<[f32; 3]>,
    tangent_geoms: Vec<TangentGeom>,
}

/// One arc segment, sampled.
struct ArcBand {
    is_analytic: bool,
    is_tapered: bool,
    world_width: f32,
    points: Vec<[f32; 3]>,
    points_low: Vec<[f32; 3]>,
    widths: Vec<f32>,
}

/// The straight segments of a polyline, runs parted by NaN points.
struct StraightRuns {
    points: Vec<[f64; 3]>,
    widths: Vec<f32>,
    tangents: Vec<TangentGeom>,
}

impl BandPath<'_> {
    /// The start and end width of segment `i`.
    fn widths_at(&self, i: usize) -> (f32, f32) {
        if let Some(&(w0, w1)) = self.seg_widths.get(i) {
            (w0, w1)
        } else if self.world_width > 1e-9 {
            (self.world_width, self.world_width)
        } else {
            (0.0, 0.0)
        }
    }

    /// Segment `i` as a band, `None` when it is no arc.
    fn arc_band(&self, i: usize, tg: &TangentGeom) -> Option<ArcBand> {
        let key_vertices = self.key_vertices;
        let TangentGeom::Arc {
            center,
            axis_x,
            axis_y,
            radius,
            start_angle,
            end_angle,
        } = *tg
        else {
            return None;
        };
        let (sw, ew) = self.widths_at(i);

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

        Some(ArcBand {
            is_analytic: crate::scene::pipeline::circle_gpu::is_analytic_arc(
                radius,
                start_angle,
                end_angle,
            ),
            is_tapered: (w_at_sa - w_at_ea).abs() > 1e-6,
            world_width: sw.max(ew),
            points,
            points_low,
            widths: arc_widths,
        })
    }

    /// The straight segments. `plinegen` runs neighbouring ones on as one.
    fn straight_runs(&self, plinegen: bool) -> StraightRuns {
        let key_vertices = self.key_vertices;
        let mut straight_pts: Vec<[f64; 3]> = Vec::new();
        let mut straight_widths: Vec<f32> = Vec::new();
        let mut straight_tangents: Vec<TangentGeom> = Vec::new();
        let mut last_end: Option<[f64; 3]> = None;
        let mut last_end_w: f32 = 0.0;

        for (i, tg) in self.tangent_geoms.iter().enumerate() {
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
                let (sw, ew) = self.widths_at(i);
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
        StraightRuns {
            points: straight_pts,
            widths: straight_widths,
            tangents: straight_tangents,
        }
    }
}

impl BandPen<'_> {
    /// One wire of the polyline.
    fn wire(&self, world_width: f32, geom: WireGeom) -> WireModel {
        WireModel {
            world_width,
            name: self.name.into(),
            color: self.color,
            selected: self.selected,
            line_weight_px: self.line_weight_px,
            style: WireStyle {
                pattern_length: self.pattern_length,
                pattern: self.pattern,
                ..Default::default()
            }
            .into_optional(),
            geom: std::sync::Arc::new(geom),
            ..Default::default()
        }
    }
}

impl BandMarks {
    /// The pick triangles for the wire being made: the first one takes them.
    fn take_picks(&mut self, first: bool) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
        if first && !self.pick_tris.is_empty() {
            (
                std::mem::take(&mut self.pick_tris),
                std::mem::take(&mut self.pick_tris_low),
            )
        } else {
            (Vec::new(), Vec::new())
        }
    }
}

/// Add a constant-width arc to the batch it shares a wire with.
fn batch_arc(arc_batches: &mut Vec<ArcBatch>, tg: &TangentGeom, arc: ArcBand) {
    let width_bits = if arc.world_width == 0.0 {
        0.0f32.to_bits()
    } else {
        arc.world_width.to_bits()
    };
    if let Some(batch) = arc_batches
        .iter_mut()
        .find(|b| b.is_analytic == arc.is_analytic && b.width_bits == width_bits)
    {
        batch.points.push([f32::NAN; 3]);
        batch.points_low.push([0.0; 3]);
        batch.points.extend(arc.points);
        batch.points_low.extend(arc.points_low);
        batch.tangent_geoms.push(tg.clone());
    } else {
        arc_batches.push(ArcBatch {
            is_analytic: arc.is_analytic,
            width_bits,
            world_width: arc.world_width,
            points: arc.points,
            points_low: arc.points_low,
            tangent_geoms: vec![tg.clone()],
        });
    }
}

/// The wires of a polyline that holds arcs: its arcs, its straight segments,
/// and the bevels of the joints between their bands.
pub(super) fn split_mixed_polyline(
    path: &BandPath,
    pen: &BandPen,
    mut marks: BandMarks,
) -> Vec<WireModel> {
    let mut out: Vec<WireModel> = Vec::new();
    let mut arc_batches: Vec<ArcBatch> = Vec::new();

    // Emit arc segments (batched when uniform-width, individual when tapered)
    for (i, tg) in path.tangent_geoms.iter().enumerate() {
        let Some(arc) = path.arc_band(i, tg) else {
            continue;
        };
        if arc.is_tapered {
            let (pick_tris, pick_tris_low) = marks.take_picks(out.is_empty());
            out.push(pen.wire(
                arc.world_width,
                WireGeom {
                    points: arc.points.into(),
                    points_low: arc.points_low.into(),
                    extras: WireExtras {
                        tangent_geoms: vec![tg.clone()],
                        taper_widths: arc.widths,
                        pick_tris,
                        pick_tris_low,
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                },
            ));
            continue;
        }
        batch_arc(&mut arc_batches, tg, arc);
    }

    for batch in arc_batches {
        let (pick_tris, pick_tris_low) = marks.take_picks(out.is_empty());
        out.push(pen.wire(
            batch.world_width,
            WireGeom {
                points: batch.points.into(),
                points_low: batch.points_low.into(),
                extras: WireExtras {
                    tangent_geoms: batch.tangent_geoms,
                    pick_tris,
                    pick_tris_low,
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            },
        ));
    }

    // Collect straight lines into a line wire
    let straight = path.straight_runs(pen.plinegen);
    let (line_pts, line_pts_low) = points_to_ds(straight.points);
    if !line_pts.is_empty() {
        let line_world_width = straight.widths.iter().copied().fold(0.0f32, f32::max);
        // NaN breaks carry a 0 width; only real points decide whether the
        // band tapers, so a constant-width run keeps its mitered joints.
        let mut real_widths = line_pts
            .iter()
            .zip(&straight.widths)
            .filter(|(p, _)| p[0].is_finite())
            .map(|(_, &w)| w);
        let has_line_taper = real_widths
            .next()
            .is_some_and(|w0| real_widths.any(|w| (w - w0).abs() > 1e-6));
        let taper_widths = if has_line_taper {
            straight.widths
        } else {
            Vec::new()
        };
        let (pick_tris, pick_tris_low) = marks.take_picks(true);
        out.push(WireModel {
            point_marker: marks.point_marker.map(Box::new),
            plinegen: pen.plinegen,
            ..pen.wire(
                line_world_width,
                WireGeom {
                    points: line_pts.into(),
                    points_low: line_pts_low.into(),
                    key_vertices: path.key_vertices.to_vec(),
                    extras: WireExtras {
                        snap_pts: marks.snap_pts,
                        tangent_geoms: straight.tangents,
                        taper_widths,
                        pick_tris,
                        pick_tris_low,
                        ..Default::default()
                    }
                    .into_optional(),
                },
            )
        });
    } else if let Some(first_arc) = out.first_mut() {
        first_arc.set_snap_pts(marks.snap_pts);
        first_arc.key_vertices = path.key_vertices.to_vec();
        if first_arc.pick_tris.is_empty() && !marks.pick_tris.is_empty() {
            let geom = first_arc.geom_mut();
            geom.pick_tris = marks.pick_tris;
            geom.pick_tris_low = marks.pick_tris_low;
        }
    }

    // A dashed band leaves its joints open as the dashes fall.
    if pen.pattern_length <= 0.0 {
        let bevels = arc_joint_bevels(
            path.tangent_geoms,
            path.key_vertices,
            path.seg_widths,
            path.world_width,
        );
        if !bevels.is_empty() {
            let (fill_tris, fill_tris_low) = points_to_ds(bevels);
            out.push(WireModel {
                name: pen.name.into(),
                color: pen.color,
                selected: pen.selected,
                line_weight_px: pen.line_weight_px,
                geom: std::sync::Arc::new(WireGeom {
                    extras: WireExtras {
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
pub(super) fn polyline_max_width(entity: &EntityType) -> f64 {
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

/// A thickened 2-D polyline: walls stand on its edges.
pub(super) fn is_thick_extrusion(entity: &EntityType) -> bool {
    match entity {
        EntityType::LwPolyline(p) => p.thickness.abs() > 1e-10,
        EntityType::Polyline2D(p) => p.thickness.abs() > 1e-10,
        _ => false,
    }
}

pub(super) fn has_arc(tangent_geoms: &[TangentGeom]) -> bool {
    tangent_geoms
        .iter()
        .any(|tg| matches!(tg, TangentGeom::Arc { .. }))
}
