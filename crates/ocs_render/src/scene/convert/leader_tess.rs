//! How a leader draws: its path, arrowhead and hook line, styled by its
//! dimension style.

use document::entities::{Leader, LeaderPathType};
use crate::display::wire_model::TangentGeom;
use crate::entities::leader::{draws_hookline, path_points};
use glam::Vec3;

/// Per-entity tessellation entry for `Leader`. Lives here so all leader
/// tess code stays alongside the entity definition. Cross-entity dim
/// machinery (arrow shapes, `DimGeom`) lives in `scene::convert::tessellate` and
/// is reused via the dim arrow emitter so the leader matches the active
/// DIMSTYLE.
pub trait LeaderTess {
    fn tessellate(
        &self,
        document: &document::Document,
        handle: document::Handle,
        selected: bool,
        entity_color: [f32; 4],
        line_weight_px: f32,
        anno_scale: f32,
    ) -> Vec<crate::display::wire_model::WireModel>;
}

#[test]
fn zero_scale_override_sizes_the_arrow_at_the_annotation_scale() {
    use crate::entities::dim_override as dov;
    use document::{types::Vector3, xdata::XDataValue, Document, Handle};

    let doc = Document::new();
    let mut leader = Leader::from_vertices(vec![Vector3::ZERO, Vector3::new(1000., 0., 0.)]);
    leader.arrow_enabled = true;
    dov::set_on_common(&mut leader.common, dov::DIMASZ, Some(XDataValue::Real(1.5)));
    dov::set_on_common(&mut leader.common, dov::DIMSCALE, Some(XDataValue::Real(0.)));
    let arrow = |scale| {
        let wire = leader.tessellate(&doc, Handle::NULL, false, [1.; 4], 1., scale).remove(0);
        wire.fill_tris.iter().map(|p| p[0]).fold(0f32, f32::max)
    };
    assert!(arrow(1.) > 0.);
    assert!((arrow(100.) - 100. * arrow(1.)).abs() < 1e-4);
}

#[test]
fn a_spline_leader_is_drawn_as_a_curve_behind_its_arrowhead() {
    use document::{types::Vector3, Document, Handle};

    let at = |x, y| Vector3::new(x, y, 0.);
    let mut leader = Leader::from_vertices(vec![at(0., 0.), at(10., 12.), at(30., 14.)]);
    leader.path_type = LeaderPathType::Spline;
    leader.arrow_enabled = true;
    let wire = leader.tessellate(&Document::new(), Handle::NULL, false, [1.; 4], 1., 10.).remove(0);
    let line: Vec<[f32; 3]> = wire.points.iter().copied().take_while(|p| !p[0].is_nan()).collect();
    assert!(line.len() > 8, "{} points", line.len());
    // It bends evenly, through the vertex between, with no hook at the end.
    for v in &leader.vertices[1..] {
        assert!(line.iter().any(|p| (p[0] - v.x as f32).hypot(p[1] - v.y as f32) < 1e-3));
    }
    let end = wire.points.iter().map(|p| p[0]).fold(0f32, f32::max);
    assert!((end - 30.).abs() < 1e-3, "{end}");
    let steps: Vec<Vec3> = line.windows(2).map(|p| Vec3::from(p[1]) - Vec3::from(p[0])).collect();
    for pair in steps.windows(2) {
        assert!(pair[0].angle_between(pair[1]) < 0.3, "{pair:?}");
    }
    // The annotation's side: the curve arrives level.
    let last = steps.last().unwrap();
    assert!((last.y / last.x).abs() < 0.1, "{last}");
    // It starts at the base of the arrowhead, and the arrowhead lies along it.
    let tip = wire.fill_tris.iter().any(|p| p[0].hypot(p[1]) < 1e-6);
    assert!(tip, "the arrowhead is at the first vertex");
    let start = Vec3::from(line[0]);
    assert!(start.length() > 0.15, "{start}");
    assert!(start.angle_between(steps[0]) < 0.2, "{start} {}", steps[0]);
}

impl LeaderTess for Leader {
    fn tessellate(
        &self,
        document: &document::Document,
        handle: document::Handle,
        selected: bool,
        entity_color: [f32; 4],
        line_weight_px: f32,
        anno_scale: f32,
    ) -> Vec<crate::display::wire_model::WireModel> {
        use crate::entities::dim_override as dov;
        use crate::display::dim_geom::{append_arrow, ArrowKind, DimGeom};
        use crate::scene::convert::tessellate::arrow_from_block_by_colour;
        use crate::display::wire_model::WireModel;
        let xd = &self.common.extended_data;
        // Dim-line colour: a per-object ACAD_DSTYLE override (code 176, an ACI
        // index) wins over the assigned dim style's DIMCLRD; ByLayer / ByBlock
        // (0 / 256) and no setting fall through to the entity colour.
        let color = if selected {
            WireModel::SELECTED
        } else {
            let dim_clr = dov::int(xd, dov::DIMCLRD).or_else(|| {
                crate::entities::dimension::leader_source_style(document, &self.dimension_style)
                    .map(|s| s.dimclrd)
            });
            match dim_clr {
                Some(idx) if idx != 0 && idx != 256 => {
                    crate::display::tess_util::aci_to_rgba(
                        &document::types::Color::from_index(idx),
                    )
                }
                _ => entity_color,
            }
        };
        // A concrete DIMLWD override sets the leader line's weight; ByLayer /
        // ByBlock / Default and no override keep the resolved weight passed in.
        let line_weight_px = match dov::int(xd, dov::DIMLWD) {
            Some(lwd) if lwd >= 0 => crate::scene::view::render::lineweight_to_px(
                &document::types::LineWeight::from_value(lwd),
            ),
            _ => line_weight_px,
        };
        let name = handle.value().to_string();
        let p3 = |v: &document::types::Vector3| -> [f32; 3] {
            [(v.x) as f32, (v.y) as f32, (v.z) as f32]
        };

        let verts = &self.vertices;

        if verts.len() < 2 {
            return vec![WireModel {
                name: name.into(),
                color,
                selected,
                line_weight_px,
                ..Default::default()
            }];
        }

        // Build all geometry in absolute f64 and RTE-split at the end. At UTM
        // coordinates a raw `v.x as f32` quantises to ~0.5 units, which flattens
        // the oblique arrow tick into a horizontal line and jitters the path.
        let origin = [verts[0].x, verts[0].y, verts[0].z];
        let mut points: Vec<[f64; 3]> = path_points(self);
        let curved = self.path_type == LeaderPathType::Spline;
        let mut tangents: Vec<TangentGeom> = Vec::new();
        let key_vertices: Vec<[f64; 3]> = verts.iter().map(|v| [v.x, v.y, v.z]).collect();
        let mut fill_tris: Vec<[f64; 3]> = Vec::new();
        // The members of a custom arrow block with a colour of their own,
        // each drawn in that colour beside the leader.
        let mut coloured: Vec<WireModel> = Vec::new();
        // The frame of a filled arrowhead: a wire of its own, without weight.
        let mut fill_edges: Vec<[f64; 3]> = Vec::new();

        for i in 0..if curved { 0 } else { verts.len() - 1 } {
            tangents.push(TangentGeom::Line {
                p1: p3(&verts[i]),
                p2: p3(&verts[i + 1]),
            });
        }

        let style = crate::entities::dimension::leader_source_style(document, &self.dimension_style);
        // A zero DIMSCALE override explicitly requests annotation scaling.
        // Only an absent override inherits the style's fixed scale.
        // An annotative leader is sized by the annotation scale, as an
        // annotative dimension is; the DIMSCALE it still stores is inert.
        let annotative =
            crate::entities::annotative::object_is_annotative(document, &self.common);
        let dim_scale = dov::real(xd, dov::DIMSCALE)
            .or_else(|| style.map(|s| s.dimscale))
            .filter(|v| *v > 1e-6 && !annotative)
            .unwrap_or(anno_scale as f64);
        if self.arrow_enabled {
            // Resolve the active dim style → DIMLDRBLK to pick the arrow shape.
            // DIMASZ × DIMSCALE drives the size when available; otherwise fall
            // back to the legacy text-height heuristic.
            let ovr_asz = dov::real(xd, dov::DIMASZ);
            let arrow_size = match (ovr_asz, style) {
                (Some(a), _) => (a * dim_scale) as f32,
                (None, Some(s)) => (s.dimasz * dim_scale) as f32,
                (None, None) => (self.text_height as f32).max(1.0) * anno_scale,
            };
            let arrow_blk = dov::handle(xd, dov::DIMLDRBLK).or_else(|| style.map(|s| s.dimldrblk));
            let (arrow, parts) = match arrow_blk {
                Some(h) => arrow_from_block_by_colour(document, h, arrow_size.max(0.001)),
                None => (
                    ArrowKind::Triangle {
                        size: arrow_size.max(0.001),
                        filled: true,
                        size_mul: 1.0,
                    },
                    Vec::new(),
                ),
            };

            let tip = &verts[0];
            let next = &verts[1];
            let dx = (next.x - tip.x) as f32;
            let dy = (next.y - tip.y) as f32;
            let len = (dx * dx + dy * dy).sqrt().max(1e-9);
            // On a curve the arrowhead points from where the curve leaves it.
            let under_arrow = |p: &[f64; 3]| {
                (p[0] - tip.x).hypot(p[1] - tip.y) < f64::from(arrow_size)
            };
            let dir = if curved {
                let base = points.iter().copied().find(|p| !under_arrow(p));
                let base = base.unwrap_or([next.x, next.y, next.z]);
                Vec3::new((base[0] - tip.x) as f32, (base[1] - tip.y) as f32, 0.0)
                    .normalize_or(Vec3::X)
            } else {
                Vec3::new(dx / len, dy / len, 0.0)
            };
            // Omit the arrowhead when it is larger than the first leader segment
            // it would sit on: an oversized arrow on a short pointer is
            // suppressed, not drawn overshooting the segment. Without this an
            // annotation-scaled arrow (DIMASZ sized for a bigger plot) paints a
            // stray stroke longer than the leader itself.
            if arrow_size <= len {
                // Emit the arrow around a local origin (the tip) so
                // `append_arrow`'s f32 math stays precise, then lift each point
                // back to absolute f64. Reuse the dim arrow emitter so the
                // leader shape matches the DIMSTYLE in use (Closed Filled by
                // default, Dot, Tick, …).
                let mut arrow_geom = DimGeom::new();
                append_arrow(&mut arrow_geom, Vec3::ZERO, dir, &arrow);
                let lift = |p: &[f32; 3]| -> [f64; 3] {
                    [
                        p[0] as f64 + origin[0],
                        p[1] as f64 + origin[1],
                        p[2] as f64 + origin[2],
                    ]
                };
                let (edges, strokes) = crate::display::dim_geom::split_fill_edges(
                    &arrow_geom.dim_lines,
                    &arrow_geom.arrow_fill,
                );
                if !strokes.is_empty() {
                    points.push([f64::NAN; 3]);
                    points.extend(strokes.iter().map(&lift));
                }
                fill_edges.extend(edges.iter().map(&lift));
                fill_tris.extend(arrow_geom.arrow_fill.iter().map(&lift));
                for (part_colour, part) in &parts {
                    let mut part_geom = DimGeom::new();
                    append_arrow(&mut part_geom, Vec3::ZERO, dir, part);
                    let lines: Vec<[f64; 3]> = part_geom.dim_lines.iter().map(&lift).collect();
                    let fill: Vec<[f64; 3]> = part_geom.arrow_fill.iter().map(&lift).collect();
                    let (points, points_low) =
                        crate::scene::convert::tessellate::points_to_ds(lines);
                    let (fill_tris, fill_tris_low) =
                        crate::scene::convert::tessellate::points_to_ds(fill);
                    let [r, g, b, _] = crate::display::tess_util::aci_to_rgba(part_colour);
                    coloured.push(WireModel {
                        name: name.clone().into(),
                        color: if selected { WireModel::SELECTED } else { [r, g, b, color[3]] },
                        selected,
                        line_weight_px,
                        aci: match part_colour {
                            document::types::Color::Index(index) => *index,
                            _ => 0,
                        },
                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                            points: points.into(),
                            points_low: points_low.into(),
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
                // The leader ends at a closed arrowhead's base, not under it.
                let trim = !crate::display::dim_geom::keeps_lines_to_tip();
                if let Some((_, base)) = arrow_geom.arrow_bases.first().filter(|_| trim) {
                    let base = lift(&base.to_array());
                    let hidden = if curved {
                        let line = points.iter().take_while(|p| !p[0].is_nan());
                        line.take_while(|p| under_arrow(p)).count().max(1)
                    } else {
                        1
                    };
                    points.splice(..hidden, [base]);
                }
            }
        }

        if draws_hookline(self) {
            let last = verts.last().unwrap();
            let prev = &verts[verts.len() - 2];
            let sign = if (last.x - prev.x) >= 0.0 {
                1.0_f64
            } else {
                -1.0_f64
            };
            // Hook length: DIMASZ, like the arrowhead, when a style resolves;
            // the legacy text-height heuristic otherwise.
            let mut land_len = match dov::real(xd, dov::DIMASZ).or_else(|| style.map(|s| s.dimasz))
            {
                Some(a) => a * dim_scale,
                None => self.text_height * 1.5 * anno_scale as f64,
            };
            // With DIMTAD "text above", the annotation sits on top of the hook
            // and the hook underlines it: extend to the far edge of the MTEXT's
            // laid-out extents.
            let dimtad = dov::int(xd, dov::DIMTAD)
                .or_else(|| style.map(|s| s.dimtad))
                .unwrap_or(0);
            if dimtad != 0 {
                let mt = match document.get_entity(self.annotation_handle) {
                    Some(document::entities::EntityType::MText(mt)) => {
                        Some((mt.extents_width, mt.insertion_point.x))
                    }
                    _ => None,
                };
                // Underline width: the annotation MTEXT's laid-out extents when
                // known, otherwise the leader's own stored annotation width
                // (DXF code 41) — a DXF-loaded MTEXT often has no computed
                // extents (extents_width == 0), which left the hook too short.
                let width = mt
                    .map(|(w, _)| w)
                    .filter(|w| *w > 0.0)
                    .unwrap_or(self.text_width);
                if width > 0.0 {
                    let ins_x = mt.map(|(_, x)| x).unwrap_or(last.x);
                    let to_far_edge = sign * (ins_x - last.x) + width;
                    land_len = land_len.max(to_far_edge);
                }
            }
            points.push([f64::NAN; 3]);
            points.push([last.x, last.y, last.z]);
            points.push([last.x + sign * land_len, last.y, last.z]);
        }

        // Split absolute f64 into the render/eye double-single so the GPU keeps
        // full precision at UTM coordinates (empty low bufs = absolute f32).
        let (points, points_low) = crate::scene::convert::tessellate::points_to_ds(points);
        let (fill_tris, fill_tris_low) = crate::scene::convert::tessellate::points_to_ds(fill_tris);

        let edges = (!fill_edges.is_empty()).then(|| {
            let (points, points_low) = crate::scene::convert::tessellate::points_to_ds(fill_edges);
            WireModel {
                name: name.clone().into(),
                color,
                selected,
                line_weight_px: 0.0,
                geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                    points: points.into(),
                    points_low: points_low.into(),
                    ..Default::default()
                }),
                ..Default::default()
            }
        });
        let mut wires = vec![WireModel {
            name: name.into(),
            color,
            selected,
            line_weight_px,
            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                points: points.into(),
                points_low: points_low.into(),
                key_vertices,
                extras: crate::display::wire_model::WireExtras {
                    tangent_geoms: tangents,
                    fill_tris,
                    fill_tris_low,
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        }];
        wires.extend(edges);
        wires.extend(coloured);
        wires
    }
}
