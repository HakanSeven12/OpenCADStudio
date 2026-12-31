//! The wires of one entity, by what its geometry is: a multiline, hatch strokes
//! to snap to, or what the entity's own conversion gives.

use super::polyline::{
    has_arc, is_thick_extrusion, polyline3d_dash_runs, polyline_max_width,
    polyline_segment_widths, polyline_walks_one_dash_path, split_mixed_polyline, BandMarks,
    BandPath, BandPen,
};
use super::*;
use crate::display::render_entity::RenderEntity;
use crate::display::wire_model::{WireExtras, WireGeom, WireName, WireStyle};
use crate::scene::cache::block_cache::DisplayOptions;

/// Points split into their high and low halves.
type SplitPoints = (Vec<[f32; 3]>, Vec<[f32; 3]>);

/// One entity to be drawn, and how its wires look.
pub(super) struct EntityWires<'a> {
    pub(super) document: &'a Document,
    pub(super) handle: Handle,
    pub(super) entity: &'a EntityType,
    pub(super) name: WireName,
    pub(super) selected: bool,
    pub(super) entity_color: [f32; 4],
    /// `entity_color`, or the selection colour.
    pub(super) color: [f32; 4],
    pub(super) pattern_length: f32,
    pub(super) pattern: [f32; 8],
    pub(super) line_weight_px: f32,
    /// The scale this entity takes, 1 when it is not annotative.
    pub(super) anno_scale: f32,
    pub(super) annotation_scale_handle: Option<Handle>,
    pub(super) world_per_pixel: Option<f32>,
    pub(super) bg_color: [f32; 4],
    pub(super) force_text_strokes: bool,
    pub(super) display_options: DisplayOptions,
}

/// What a cursor finds on an entity. One of its wires carries it.
#[derive(Default)]
pub(super) struct Snaps {
    pub(super) snap_pts: Vec<(glam::DVec3, SnapHint)>,
    pub(super) key_vertices: Vec<[f64; 3]>,
    pub(super) tangent_geoms: Vec<TangentGeom>,
}

impl Snaps {
    /// The polyline these are of, as its bands take it.
    fn band_path<'a>(&'a self, seg_widths: &'a [(f32, f32)], world_width: f32) -> BandPath<'a> {
        BandPath {
            tangent_geoms: &self.tangent_geoms,
            key_vertices: &self.key_vertices,
            seg_widths,
            world_width,
        }
    }
}

impl EntityWires<'_> {
    /// A wire of this entity, drawn solid.
    pub(super) fn wire(&self, geom: WireGeom) -> WireModel {
        WireModel {
            name: self.name.clone(),
            color: self.color,
            selected: self.selected,
            line_weight_px: self.line_weight_px,
            geom: std::sync::Arc::new(geom),
            ..Default::default()
        }
    }

    /// A wire of this entity, drawn with its linetype.
    fn patterned_wire(&self, geom: WireGeom) -> WireModel {
        WireModel {
            style: WireStyle {
                pattern_length: self.pattern_length,
                pattern: self.pattern,
                ..Default::default()
            }
            .into_optional(),
            ..self.wire(geom)
        }
    }

    /// A wire that draws nothing and only carries `snaps`.
    pub(super) fn snap_wire(&self, snaps: Snaps) -> WireModel {
        self.wire(WireGeom {
            key_vertices: snaps.key_vertices,
            extras: WireExtras {
                snap_pts: snaps.snap_pts,
                tangent_geoms: snaps.tangent_geoms,
                ..Default::default()
            }
            .into_optional(),
            ..Default::default()
        })
    }

    /// Fill rendering and picking use the hatch model. Only add the clipped
    /// pattern strokes to the snap geometry when the user opts in.
    pub(super) fn hatch_snap_wires(&self, hatch: &document::entities::Hatch) -> Vec<WireModel> {
        if !self.display_options.hatch_osnap || hatch.is_solid || hatch.gradient_color.enabled {
            return Vec::new();
        }
        let Some(model) = crate::scene::Scene::hatch_model_from_dxf(hatch, self.color) else {
            return Vec::new();
        };
        // A snap looks at every stroke of a wire near the cursor, so a wire
        // holds a few neighbouring ones only.
        const STROKES_PER_WIRE: usize = 32;
        model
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
                let mut wire = WireModel::solid_f64_named(
                    self.name.clone(),
                    points.clone(),
                    self.color,
                    false,
                );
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
            .collect()
    }

    /// MLINE emits one WireModel per style element so each parallel line keeps
    /// its own colour and linetype — a red Continuous line under a yellow dashed
    /// line reads as the two-tone multiline the style defines. Handled here, like
    /// Leader, because the single-colour the kernel `Lines` path can't carry
    /// per-element colour.
    pub(super) fn mline_wires(&self, m: &document::entities::MLine) -> Vec<WireModel> {
        let document = self.document;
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
                let fill_color = if self.selected {
                    WireModel::SELECTED
                } else {
                    match style.fill_color {
                        AcadColor::ByLayer | AcadColor::ByBlock => self.entity_color,
                        other => {
                            let [r, g, b, _] = crate::display::tess_util::aci_to_rgba(&other);
                            [r, g, b, self.entity_color[3]]
                        }
                    }
                };
                out.push(WireModel {
                    fill_is_2d_solid: true,
                    color: fill_color,
                    ..self.wire(WireGeom {
                        extras: WireExtras {
                            fill_tris,
                            fill_tris_low,
                            ..Default::default()
                        }
                        .into_optional(),
                        ..Default::default()
                    })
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
            let wcolor = if self.selected {
                WireModel::SELECTED
            } else {
                element_color
            };
            let (pattern_length, pattern) = if self.selected {
                (0.0, [0.0; 8])
            } else {
                (element_pattern_length, element_pattern)
            };
            let element_linetype = Some(l.linetype.clone());
            let (pts, pts_low) = points_to_ds(l.points);
            let mut wire = WireModel {
                color: wcolor,
                aci,
                plinegen: false,
                style: WireStyle {
                    pattern_length,
                    pattern,
                    ..Default::default()
                }
                .into_optional(),
                ..self.wire(WireGeom {
                    points: pts.into(),
                    points_low: pts_low.into(),
                    extras: WireExtras {
                        element_linetype,
                        element_color: Some(l.color),
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                })
            };

            // Snap / key vertices ride the first emitted wire only (they describe
            // the whole entity, not one element).
            if !snap_attached {
                wire.set_snap_pts(snap_pts.clone());
                wire.key_vertices = key_vertices.clone();
                snap_attached = true;
            }
            out.push(wire);
        }
        out
    }

    /// What the entity's own conversion gives, and the boxes the background of
    /// an MTEXT stands behind. `None` for the entities it does not cover.
    pub(super) fn converted(&self) -> Option<(RenderEntity, Vec<[f32; 4]>)> {
        let (document, entity) = (self.document, self.entity);
        let (world_per_pixel, anno_scale) = (self.world_per_pixel, self.anno_scale);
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
        let te = if world_per_pixel.is_none() && self.pattern_length > 0.0 {
            crate::entities::curve::with_fine_curves(convert_entity)
        } else {
            convert_entity()
        };
        te.map(|te| (te, covered))
    }

    /// The wires of what the entity's conversion gave.
    pub(super) fn converted_wires(&self, te: RenderEntity, covered: &[[f32; 4]]) -> Vec<WireModel> {
        let (document, entity) = (self.document, self.entity);
        let mut snaps = Snaps {
            snap_pts: te.snap_pts,
            key_vertices: te.key_vertices,
            tangent_geoms: te.tangent_geoms,
        };
        if let Some(center) = geometric_center(entity) {
            snaps.snap_pts.push((center, SnapHint::GeometricCenter));
        }
        match te.object {
            // ── Text / MText: pre-tessellated glyph strokes ───────────────
            RenderObject::Text(stroke_groups) => self.text_wires(stroke_groups, snaps, covered),

            // ── Standard topology objects ─────────────────────────────────
            RenderObject::Dot(position) => vec![self.dot_wire(position, snaps)],

            RenderObject::Lines(points) => {
                self.line_wires(points, snaps, te.fill_tris, te.pick_tris)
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
                let pattern_stations = crate::display::wire_model::encode_pattern_stations(
                    stations,
                    source_length,
                    &point_segments,
                    &station_pieces,
                );
                let base = WireModel {
                    plinegen,
                    ..self.patterned_wire(WireGeom {
                        points: local_pts.into(),
                        points_low: local_pts_low.into(),
                        key_vertices: snaps.key_vertices,
                        extras: WireExtras {
                            snap_pts: snaps.snap_pts,
                            tangent_geoms: snaps.tangent_geoms,
                            pattern_stations,
                            ..Default::default()
                        }
                        .into_optional(),
                    })
                };
                boundary_wires(base, separate_runs, solid)
            }

            RenderObject::SegmentedLines(points) => {
                let (local_pts, local_pts_low) = points_to_ds(points);
                // A wide polyline with PLINEGEN=0 arrives here: same shader-band
                // treatment as the Contour arm, restarting the dash per segment.
                let (pick_tris, pick_tris_low) = points_to_ds(te.pick_tris);
                let world_width = polyline_band_width(entity, document.header.fill_mode);
                if has_arc(&snaps.tangent_geoms)
                    && !is_thick_extrusion(entity)
                    && is_2d_polyline(entity)
                    && !polyline_walks_one_dash_path(entity, document, self.pattern_length)
                {
                    let point_marker =
                        crate::entities::point::relative_marker_spec(entity, document);
                    return split_mixed_polyline(
                        &snaps.band_path(&polyline_segment_widths(entity), world_width),
                        &self.band_pen(false),
                        BandMarks {
                            snap_pts: snaps.snap_pts.clone(),
                            point_marker,
                            pick_tris,
                            pick_tris_low,
                        },
                    );
                }
                vec![WireModel {
                    world_width,
                    plinegen: false,
                    ..self.patterned_wire(WireGeom {
                        points: local_pts.into(),
                        points_low: local_pts_low.into(),
                        key_vertices: snaps.key_vertices,
                        extras: WireExtras {
                            snap_pts: snaps.snap_pts,
                            tangent_geoms: snaps.tangent_geoms,
                            pick_tris,
                            pick_tris_low,
                            ..Default::default()
                        }
                        .into_optional(),
                    })
                }]
            }

            RenderObject::TaperedLines(points, widths) => {
                let (pick_tris, pick_tris_low) = points_to_ds(te.pick_tris);
                let world_width = widths.iter().copied().fold(0.0f32, f32::max);
                if has_arc(&snaps.tangent_geoms) && is_2d_polyline(entity) {
                    return split_mixed_polyline(
                        &snaps.band_path(&polyline_segment_widths(entity), world_width),
                        &self.band_pen(true),
                        BandMarks {
                            snap_pts: snaps.snap_pts.clone(),
                            point_marker: None,
                            pick_tris,
                            pick_tris_low,
                        },
                    );
                }

                // A wide polyline whose width varies: one continuous band wire
                // carrying a per-point width; the shader interpolates each
                // segment's two endpoint widths. `world_width` (the widest edge)
                // stays as the constant fallback for PDF export + a hairline
                // floor when zoomed out.
                let (local_pts, local_pts_low) = points_to_ds(points);
                vec![WireModel {
                    world_width,
                    ..self.patterned_wire(WireGeom {
                        points: local_pts.into(),
                        points_low: local_pts_low.into(),
                        key_vertices: snaps.key_vertices,
                        extras: WireExtras {
                            snap_pts: snaps.snap_pts,
                            tangent_geoms: snaps.tangent_geoms,
                            taper_widths: widths,
                            pick_tris,
                            pick_tris_low,
                            ..Default::default()
                        }
                        .into_optional(),
                    })
                }]
            }
        }
    }

    fn band_pen(&self, plinegen: bool) -> BandPen<'_> {
        BandPen {
            name: &self.name,
            color: self.color,
            selected: self.selected,
            pattern_length: self.pattern_length,
            pattern: self.pattern,
            line_weight_px: self.line_weight_px,
            plinegen,
        }
    }

    fn dot_wire(&self, position: [f64; 3], snaps: Snaps) -> WireModel {
        let dot = dot_wire_model(
            self.name.clone(),
            self.color,
            self.selected,
            position,
            self.world_per_pixel,
        );
        if snaps.key_vertices.is_empty()
            && snaps.tangent_geoms.is_empty()
            && matches!(snaps.snap_pts.as_slice(), [(_, SnapHint::Node)])
        {
            return dot;
        }
        WireModel {
            node_snap_from_dot: false,
            geom: std::sync::Arc::new(WireGeom {
                points: dot.points.clone(),
                points_low: dot.points_low.clone(),
                key_vertices: snaps.key_vertices,
                extras: WireExtras {
                    snap_pts: snaps.snap_pts,
                    tangent_geoms: snaps.tangent_geoms,
                    ..Default::default()
                }
                .into_optional(),
            }),
            ..dot
        }
    }

    /// Points are world-space f64 from entity converters (polyline,
    /// leader, mesh, solid2d, etc.). Subtract world_offset in f64
    /// and split into double-single (high, low) f32 buffers — the
    /// GPU shader pairs them so drawings at large UTM-style
    /// coordinates keep sub-unit precision in the wire model and
    /// don't jitter on camera movement.
    fn line_wires(
        &self,
        points: Vec<[f64; 3]>,
        mut snaps: Snaps,
        fill_tris: Vec<[f64; 3]>,
        pick_tris: Vec<[f64; 3]>,
    ) -> Vec<WireModel> {
        let entity = self.entity;
        let (points, vertex_runs) =
            polyline3d_dash_runs(entity, points, self.pattern_length, &self.display_options);
        let points = points_to_ds(points);
        let (fill_tris, fill_tris_low) = points_to_ds(fill_tris);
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
        let picks = points_to_ds(pick_tris);
        let mut out = Vec::new();

        if !points.0.is_empty() {
            let is_flat_fill =
                matches!(entity, EntityType::Solid(_)) && !fill_is_3d && !fill_tris.is_empty();
            let pen = self.edge_pen(is_flat_fill, !vertex_runs);
            let edge_snaps = std::mem::take(&mut snaps);
            if fill_tris.is_empty()
                && has_arc(&edge_snaps.tangent_geoms)
                && !is_thick_extrusion(entity)
                && is_2d_polyline(entity)
                && !polyline_walks_one_dash_path(entity, self.document, pen.pattern_length)
            {
                let world_width = polyline_band_width(entity, self.document.header.fill_mode);
                let (pick_tris, pick_tris_low) = picks;
                out.extend(split_mixed_polyline(
                    &edge_snaps.band_path(&polyline_segment_widths(entity), world_width),
                    &pen,
                    BandMarks {
                        snap_pts: edge_snaps.snap_pts.clone(),
                        point_marker: crate::entities::point::relative_marker_spec(
                            entity,
                            self.document,
                        ),
                        pick_tris,
                        pick_tris_low,
                    },
                ));
            } else {
                out.push(WireModel {
                    fill_is_3d,
                    ..self.edge_wire(&pen, points, edge_snaps, picks)
                });
            }
        }

        if !fill_tris.is_empty() {
            let Snaps {
                snap_pts,
                key_vertices,
                tangent_geoms,
            } = std::mem::take(&mut snaps);
            out.push(WireModel {
                fill_is_3d,
                fill_is_2d_solid: matches!(entity, EntityType::Solid(_)),
                ..self.wire(WireGeom {
                    key_vertices,
                    extras: WireExtras {
                        snap_pts,
                        tangent_geoms,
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
                })
            });
        }

        if out.is_empty() {
            out.push(self.snap_wire(snaps));
        }
        out
    }

    /// How the edges of a `Lines` entity are drawn.
    fn edge_pen(&self, is_flat_fill: bool, plinegen: bool) -> BandPen<'_> {
        let entity = self.entity;
        // The perimeter of a flat filled SOLID only frames the fill:
        // it takes no lineweight, which would blunt an arrowhead's tip.
        let line_weight_px = if is_flat_fill { 0.0 } else { self.line_weight_px };
        // A thickened wide polyline's extrusion — its corner / cap
        // edges frame the solid tube and read black (like
        // solid-with-edges outlines), while the tube fill keeps the
        // entity colour. A thickened polyline without width has no
        // fill, so its edges are all there is and keep the entity
        // colour.
        let color = if is_thick_extrusion(entity) && polyline_max_width(entity) > 1e-9 {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            self.color
        };
        // Basic curves keep their resolved linetype.
        let (pattern_length, pattern) = if matches!(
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
        ) || matches!(entity, EntityType::Polyline3D(_))
            && self.display_options.linetype_3d_pline != 0
        {
            (self.pattern_length, self.pattern)
        } else {
            (0.0, [0.0; 8])
        };
        BandPen {
            color,
            pattern_length,
            pattern,
            line_weight_px,
            ..self.band_pen(plinegen)
        }
    }

    /// The edges of a `Lines` entity as one wire.
    fn edge_wire(
        &self,
        pen: &BandPen,
        (points, points_low): SplitPoints,
        snaps: Snaps,
        (pick_tris, pick_tris_low): SplitPoints,
    ) -> WireModel {
        let point_marker = crate::entities::point::relative_marker_spec(self.entity, self.document);
        let world_width = polyline_band_width(self.entity, self.document.header.fill_mode);
        let tangent_from_points = point_marker.is_none()
            && world_width <= 0.0
            && points.len() == 2
            && snaps.key_vertices.len() == 2
            && pick_tris.is_empty()
            && matches!(
                snaps.tangent_geoms.as_slice(),
                [TangentGeom::Line { p1, p2 }]
                if *p1 == points[0]
                    && *p2 == points[1]
                    && p1.iter().chain(p2).all(|v| v.is_finite())
            );
        let tangent_geoms = if tangent_from_points {
            Vec::new()
        } else {
            snaps.tangent_geoms
        };
        WireModel {
            point_marker: point_marker.map(Box::new),
            world_width,
            tangent_from_points,
            plinegen: pen.plinegen,
            color: pen.color,
            line_weight_px: pen.line_weight_px,
            style: WireStyle {
                pattern_length: pen.pattern_length,
                pattern: pen.pattern,
                ..Default::default()
            }
            .into_optional(),
            ..self.wire(WireGeom {
                points: points.into(),
                points_low: points_low.into(),
                key_vertices: snaps.key_vertices,
                extras: WireExtras {
                    snap_pts: snaps.snap_pts,
                    tangent_geoms,
                    pick_tris,
                    pick_tris_low,
                    ..Default::default()
                }
                .into_optional(),
            })
        }
    }

    /// The outline of an entity without a conversion of its own: Viewport,
    /// Insert, Hatch, Ole2Frame, and the boundary of a REGION.
    pub(super) fn fallback_wires(&self) -> Vec<WireModel> {
        let (document, entity) = (self.document, self.entity);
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
        let mut wires = vec![self.patterned_wire(WireGeom {
            points: points.into(),
            points_low: points_low.into(),
            key_vertices,
            extras: WireExtras {
                snap_pts,
                tangent_geoms,
                ..Default::default()
            }
            .into_optional(),
        })];
        if matches!(entity, EntityType::Region(_)) {
            // Reuse the analytical boundary decomposition without applying EXPLODE:
            // the document stays untouched and every piece retains the REGION's
            // source handle. Separate wires keep holes and disconnected edges from
            // acquiring fictitious joining segments or chord midpoint snaps.
            for piece in crate::scene::explode::explode_entity(entity, document) {
                let mut boundary = tessellate(
                    document,
                    self.handle,
                    &piece,
                    WireDraw {
                        selected: self.selected,
                        color: self.entity_color,
                        pattern_length: self.pattern_length,
                        pattern: self.pattern,
                        line_weight_px: self.line_weight_px,
                        anno_scale: self.anno_scale,
                        annotation_scale_handle: self.annotation_scale_handle,
                        world_per_pixel: self.world_per_pixel,
                        bg_color: self.bg_color,
                        force_text_strokes: self.force_text_strokes,
                        display_options: self.display_options,
                    },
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
}

fn is_2d_polyline(entity: &EntityType) -> bool {
    matches!(
        entity,
        EntityType::LwPolyline(_) | EntityType::Polyline2D(_)
    )
}

/// The wires of a band boundary: `base` whole or one wire for each of its runs,
/// and the lines drawn Continuous beside it.
fn boundary_wires(base: WireModel, separate_runs: bool, solid: Vec<[f64; 3]>) -> Vec<WireModel> {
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
                    geom: std::sync::Arc::new(WireGeom {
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
            geom: std::sync::Arc::new(WireGeom {
                points: solid_pts.into(),
                points_low: solid_pts_low.into(),
                key_vertices: base.key_vertices.clone(),
                extras: WireExtras {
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
    wires
}
