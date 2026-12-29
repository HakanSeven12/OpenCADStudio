//! How a multileader draws: leaders, landing, arrowheads, its text or block
//! content and frame, in the scale and viewport it is shown in.

use document::entities::MultiLeader;

use crate::entities::multileader::*;
use crate::entities::multileader_plane::{level_in, own_plane};
use crate::entities::multileader_text::{reading_angle, LeaderText};
use crate::entities::transform::WorkingPlane;
use crate::display::wire_model::TangentGeom;
use document::entities::MultiLeaderPathType;
use glam::DVec3;

/// Per-entity tessellation entry for `MultiLeader`. Returns multiple
/// `WireModel`s (leader/dogleg + arrow fill, optional block content,
/// text strokes, frame, background fill) so each piece can carry its
/// own colour.
pub trait MultiLeaderTess {
    fn tessellate(
        &self,
        document: &document::Document,
        handle: document::Handle,
        selected: bool,
        entity_color: [f32; 4],
        line_weight_px: f32,
        anno_scale: f32,
        active_viewport: Option<document::Handle>,
        annotation_scale_handle: Option<document::Handle>,
        block_cache: Option<&crate::scene::cache::block_cache::BlockCache>,
        view_aabb: Option<[f32; 4]>,
        world_per_pixel: Option<f32>,
        bg_color: [f32; 4],
        complex_lt_anno: f32,
        display_options: crate::scene::cache::block_cache::DisplayOptions,
    ) -> Vec<crate::display::wire_model::WireModel>;
}

impl MultiLeaderTess for MultiLeader {
    fn tessellate(
        &self,
        document: &document::Document,
        handle: document::Handle,
        selected: bool,
        entity_color: [f32; 4],
        line_weight_px: f32,
        anno_scale: f32,
        active_viewport: Option<document::Handle>,
        annotation_scale_handle: Option<document::Handle>,
        block_cache: Option<&crate::scene::cache::block_cache::BlockCache>,
        view_aabb: Option<[f32; 4]>,
        world_per_pixel: Option<f32>,
        bg_color: [f32; 4],
        complex_lt_anno: f32,
        display_options: crate::scene::cache::block_cache::DisplayOptions,
    ) -> Vec<crate::display::wire_model::WireModel> {
        // The leader, text and mask are laid out in f32. At large absolute
        // coordinates (survey drawings far from the origin) f32 steps grow to
        // tens of units, so a label collapses: its mask shrinks to nothing and
        // its text and leader snap to rounded points. Build everything around
        // the text location instead, then lift the wires back to world
        // double-single, like the MLINE complex-linetype path does.
        let o = self.context.text_location;
        let origin = [o.x, o.y, o.z];
        let mut local = self.clone();
        local.translate(document::types::Vector3::new(-o.x, -o.y, -o.z));
        // Only whether there is a plane tells how the text is placed.
        local.context.base_point = self.context.base_point;
        // One in a plane of its own is laid out in its object coordinates, where
        // that plane is level, and its wires are stood up afterwards. With the
        // plane goes what that adds to the angle of the text seen from above.
        let stands = own_plane(self).map(|plane| {
            let [reading, _] = reading_axes(self);
            (plane, reading.y.atan2(reading.x) - reading_angle(self))
        });
        if let Some((plane, _)) = stands {
            level_in(&mut local, plane);
        }
        let (mut wires, world_wires) = local.tessellate_in_frame(
            self,
            document,
            handle,
            selected,
            entity_color,
            line_weight_px,
            anno_scale,
            active_viewport,
            annotation_scale_handle,
            block_cache,
            view_aabb,
            world_per_pixel,
            bg_color,
            complex_lt_anno,
            display_options,
        );
        for (i, wire) in wires.iter_mut().enumerate() {
            if !world_wires.contains(&i) {
                if let Some((plane, turn)) = stands {
                    stand_wire_up(wire, plane, turn as f32);
                }
                lift_wire_to_world(wire, origin);
            }
        }
        wires
    }
}

/// Take a wire that was laid out level to `plane`, about the origin both share.
/// `turn` is what that adds to the angle of its text seen from above.
pub(super) fn stand_wire_up(
    w: &mut crate::display::wire_model::WireModel,
    plane: WorkingPlane,
    turn: f32,
) {
    use crate::display::wire_model::WireModel;
    let stand = |p: [f64; 3]| -> [f64; 3] { plane.to_world(p.into()).into() };
    let stand_f32 = |p: &mut [f32; 3]| *p = stand(p.map(f64::from)).map(|v| v as f32);
    if w.aabb != WireModel::UNBOUNDED_AABB {
        let [left, bottom, right, top] = w.aabb.map(f64::from);
        let corners = [[left, bottom], [right, bottom], [right, top], [left, top]];
        let mut seen = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for [x, y, _] in corners.map(|[x, y]| stand([x, y, 0.0])) {
            seen[0] = seen[0].min(x);
            seen[1] = seen[1].min(y);
            seen[2] = seen[2].max(x);
            seen[3] = seen[3].max(y);
        }
        w.aabb = seen.map(|v| v as f32);
    }
    w.map_text_layout(&stand, 1.0, turn);
    let geom = w.geom_mut();
    let drawn = geom.points.iter_mut().filter(|p| p[0].is_finite());
    drawn.for_each(stand_f32);
    if let Some(extras) = geom.extras.as_deref_mut() {
        let fills = extras.fill_tris.iter_mut();
        fills.chain(&mut extras.pick_tris).for_each(stand_f32);
        for (p, _) in &mut extras.snap_pts {
            *p = plane.to_world(*p);
        }
        for tangent in &mut extras.tangent_geoms {
            if let TangentGeom::Line { p1, p2 } = tangent {
                [p1, p2].into_iter().for_each(stand_f32);
            }
        }
    }
    for v in &mut w.key_vertices {
        *v = stand(*v);
    }
}

/// Shift a wire built around `origin` back to world coordinates: everything
/// `shift_wire_to_world` covers plus the fills, pick triangles, snap points,
/// key vertices and tangents a MULTILEADER emits.
pub(super) fn lift_wire_to_world(
    w: &mut crate::display::wire_model::WireModel,
    origin: [f64; 3],
) {
    use crate::scene::convert::tessellate::{shift_wire_to_world, split_ds_xyz};
    shift_wire_to_world(w, origin);
    let lift = |tris: &mut Vec<[f32; 3]>, low: &mut Vec<[f32; 3]>| {
        if tris.is_empty() {
            return;
        }
        let mut hi = Vec::with_capacity(tris.len());
        let mut lo = Vec::with_capacity(tris.len());
        for (i, p) in tris.iter().enumerate() {
            let l = low.get(i).copied().unwrap_or([0.0; 3]);
            let (h, l) = split_ds_xyz(
                p[0] as f64 + l[0] as f64 + origin[0],
                p[1] as f64 + l[1] as f64 + origin[1],
                p[2] as f64 + l[2] as f64 + origin[2],
            );
            hi.push(h);
            lo.push(l);
        }
        *tris = hi;
        *low = lo;
    };
    let offset = DVec3::from_array(origin);
    let geom = w.geom_mut();
    if let Some(extras) = geom.extras.as_deref_mut() {
        lift(&mut extras.fill_tris, &mut extras.fill_tris_low);
        lift(&mut extras.pick_tris, &mut extras.pick_tris_low);
        for (p, _) in &mut extras.snap_pts {
            *p += offset;
        }
        for tangent in &mut extras.tangent_geoms {
            if let TangentGeom::Line { p1, p2 } = tangent {
                for p in [p1, p2] {
                    for k in 0..3 {
                        p[k] = (p[k] as f64 + origin[k]) as f32;
                    }
                }
            }
        }
        for run in &mut extras.searchable_text {
            for k in 0..3 {
                run.origin[k] += origin[k];
            }
        }
    }
    for v in &mut w.key_vertices {
        for k in 0..3 {
            v[k] += origin[k];
        }
    }
}

/// Tessellation of a MULTILEADER already moved into a local frame.
trait MultiLeaderFrameTess {
    /// `world` is the same leader at its real position: block content is
    /// expanded from it, since the block path keeps its own precision.
    /// Returns the wires and the range of those already in world coordinates.
    fn tessellate_in_frame(
        &self,
        world: &MultiLeader,
        document: &document::Document,
        handle: document::Handle,
        selected: bool,
        entity_color: [f32; 4],
        line_weight_px: f32,
        anno_scale: f32,
        active_viewport: Option<document::Handle>,
        annotation_scale_handle: Option<document::Handle>,
        block_cache: Option<&crate::scene::cache::block_cache::BlockCache>,
        view_aabb: Option<[f32; 4]>,
        world_per_pixel: Option<f32>,
        bg_color: [f32; 4],
        complex_lt_anno: f32,
        display_options: crate::scene::cache::block_cache::DisplayOptions,
    ) -> (
        Vec<crate::display::wire_model::WireModel>,
        std::ops::Range<usize>,
    );
}

impl MultiLeaderFrameTess for MultiLeader {
    fn tessellate_in_frame(
        &self,
        world: &MultiLeader,
        document: &document::Document,
        handle: document::Handle,
        selected: bool,
        entity_color: [f32; 4],
        line_weight_px: f32,
        anno_scale: f32,
        active_viewport: Option<document::Handle>,
        annotation_scale_handle: Option<document::Handle>,
        block_cache: Option<&crate::scene::cache::block_cache::BlockCache>,
        view_aabb: Option<[f32; 4]>,
        world_per_pixel: Option<f32>,
        bg_color: [f32; 4],
        complex_lt_anno: f32,
        display_options: crate::scene::cache::block_cache::DisplayOptions,
    ) -> (
        Vec<crate::display::wire_model::WireModel>,
        std::ops::Range<usize>,
    ) {
        use crate::scene::convert::tessellate::{
            append_arrow, arrow_from_block, color_or_inherit, own_colour_arrow_wires, ArrowKind,
            DimGeom,
        };
        use crate::display::wire_model::{SnapHint, TangentGeom, WireModel};
        use glam::Vec3;
        let ml = self;
        // line_color falls back to the entity colour when the MultiLeader's own
        // colour is ByBlock/ByLayer; otherwise the leader uses its stored hue.
        let line_color = if selected {
            WireModel::SELECTED
        } else {
            color_or_inherit(&ml.line_color, entity_color)
        };
        // ml.line_weight is the leader-line weight override. Negative codes
        // (ByLayer/ByBlock/Default) fall through to the entity's already-resolved
        // pixel width.
        let leader_lw_px = match ml.line_weight {
            document::types::LineWeight::Value(v) if v >= 0 => (v as f32 / 100.0) * (96.0 / 25.4),
            _ => line_weight_px,
        };
        // ml.line_type_handle — resolve via line_types table by handle and apply
        // the resulting dash pattern to the leader wire.
        let lt_scale = document.header.linetype_scale as f32 * ml.common.linetype_scale as f32;
        let (leader_pat_len, leader_pat) = match ml.line_type_handle {
            Some(h) if !h.is_null() => {
                let name = document
                    .line_types
                    .iter()
                    .find(|lt| lt.handle == h)
                    .map(|lt| lt.name.clone());
                match name {
                    Some(n) => crate::scene::view::render::resolve_pattern(
                        &document.line_types,
                        &n,
                        lt_scale,
                    ),
                    None => (0.0, [0.0; 8]),
                }
            }
            _ => (0.0, [0.0; 8]),
        };

        let name = handle.value().to_string();
        let nan = [f32::NAN; 3];
        let p3 = |v: &document::types::Vector3| -> [f32; 3] {
            [(v.x) as f32, (v.y) as f32, (v.z) as f32]
        };

        // ── Scaling ──────────────────────────────────────────────────────────────
        let annotative = crate::entities::annotative::mleader_is_annotative(document, ml);

        // Context sizes are resolved at their stored annotation scale.
        let stored_context_scale = ml.context.scale_factor as f32;

        // An annotative MLEADER ignores its overall scale (greyed out in the
        // properties panel); only the annotation scale resizes the context.
        let context_scale_correction = if annotative && stored_context_scale.abs() > 1.0e-12 {
            let correction = anno_scale / stored_context_scale;

            if correction.is_finite() && correction > 0.0 {
                correction
            } else {
                1.0
            }
        } else {
            1.0
        };

        // The active context stores the resolved world-space arrow size.
        // Reapplying the entity scale here makes context-sized arrows grow twice.
        let arrow_size = ml.context.arrowhead_size as f32 * context_scale_correction;
        let draw_arrow = arrow_size > 0.0;
        let invisible = ml.path_type == MultiLeaderPathType::Invisible;
        // arrowhead_handle resolves through the block records to a named arrow
        // block (matches DIMLDRBLK on Dimension). Null handle / unknown name →
        // ClosedFilled triangle.
        let arrow_kind = match ml.arrowhead_handle {
            Some(h) if !h.is_null() => arrow_from_block(document, h, arrow_size.max(0.001)),
            _ => ArrowKind::Triangle {
                size: arrow_size.max(0.001),
                filled: true,
                size_mul: 1.0,
            },
        };

        // ── Leader / arrow / dogleg points ───────────────────────────────────────
        let mut points: Vec<[f32; 3]> = Vec::new();
        let mut key_verts: Vec<[f64; 3]> = Vec::new();
        let mut snap_pts: Vec<(glam::DVec3, SnapHint)> = Vec::new();
        let mut tangents: Vec<TangentGeom> = Vec::new();
        let mut arrow_fill: Vec<[f32; 3]> = Vec::new();
        // The frame of a filled arrowhead: a wire of its own, without weight.
        let mut fill_edges: Vec<[f32; 3]> = Vec::new();
        let mut arrow_parts = Vec::new();
        let mut arrow_bases: Vec<(Vec3, Vec3)> = Vec::new();
        let mut first = true;

        let text = LeaderText::shown(ml, document, f64::from(anno_scale));
        let placed = text.as_ref().map(LeaderText::placed);
        let context_scale = f64::from(context_scale_correction);

        for root in &ml.context.leader_roots {
            let cp = &root.connection_point;
            let cp_f = p3(cp);
            let end = leader_end(ml, root, context_scale);
            let end_f = p3(&end);
            snap_pts.push((Vec3::from(end_f).as_dvec3(), SnapHint::Node));

            for line in &root.lines {
                if line.points.is_empty() {
                    continue;
                }
                let mut curve_start: Option<[f64; 3]> = None;

                if !invisible {
                    if !first {
                        points.push(nan);
                    }
                    first = false;

                    let mut ctrl: Vec<[f32; 3]> = line.points.iter().map(&p3).collect();
                    let last_f = *ctrl.last().unwrap_or(&end_f);
                    let dist =
                        ((last_f[0] - end_f[0]).powi(2) + (last_f[1] - end_f[1]).powi(2)).sqrt();
                    if dist > 1e-9 {
                        ctrl.push(end_f);
                    }
                    for &c in &ctrl {
                        key_verts.push([c[0] as f64, c[1] as f64, c[2] as f64]);
                        snap_pts.push((Vec3::from(c).as_dvec3(), SnapHint::Node));
                    }

                    if line_path_type(ml, line) == MultiLeaderPathType::Spline && ctrl.len() >= 2 {
                        let mut ctrl_f64: Vec<[f64; 3]> = ctrl
                            .iter()
                            .map(|c| [c[0] as f64, c[1] as f64, c[2] as f64])
                            .collect();
                        // The curve runs on to the landing's text end; it has
                        // no separate landing.
                        if draws_landing(ml, root) {
                            let to = landing_end(ml, root, context_scale);
                            *ctrl_f64.last_mut().unwrap() = [to.x, to.y, to.z];
                        }
                        let landing = toward_the_text(ml, root);
                        let curve = spline_into_landing(&ctrl_f64, [landing.x, landing.y]);
                        curve_start = curve.get(1).copied();
                        for pt in curve {
                            points.push([pt[0] as f32, pt[1] as f32, pt[2] as f32]);
                        }
                    } else {
                        for &c in &ctrl {
                            points.push(c);
                        }
                    }
                    for i in 0..ctrl.len().saturating_sub(1) {
                        tangents.push(TangentGeom::Line {
                            p1: ctrl[i],
                            p2: ctrl[i + 1],
                        });
                    }
                }

                // A leader of type None draws neither its arrowhead nor its
                // landing: only the content shows.
                // As a leader's, the arrowhead is left off when it is longer
                // than the first segment it would sit on (#5213).
                let first_segment = {
                    let tip = &line.points[0];
                    let next = line.points.get(1).copied().unwrap_or(end);
                    (next.x - tip.x).hypot(next.y - tip.y) as f32
                };
                if draw_arrow && !invisible && arrow_size <= first_segment {
                    let tip = &line.points[0];
                    let tip_f = p3(tip);
                    // A curve leaves the tip along its own first step.
                    let next = match curve_start {
                        Some([x, y, _]) => [x, y],
                        None => {
                            let next = line.points.get(1).copied().unwrap_or(end);
                            [next.x, next.y]
                        }
                    };
                    let dx = (next[0] - tip.x) as f32;
                    let dy = (next[1] - tip.y) as f32;
                    let dl = (dx * dx + dy * dy).sqrt().max(1e-9);
                    let dir = Vec3::new(dx / dl, dy / dl, 0.0);
                    let tip_v = Vec3::new(tip_f[0], tip_f[1], tip_f[2]);
                    // Reuse the dim/leader arrow emitter so MultiLeader's arrow
                    // matches the block referenced by arrowhead_handle.
                    let mut arrow_geom = DimGeom::new();
                    append_arrow(&mut arrow_geom, tip_v, dir, &arrow_kind);
                    let (edges, strokes) = crate::display::dim_geom::split_fill_edges(
                        &arrow_geom.dim_lines,
                        &arrow_geom.arrow_fill,
                    );
                    if !strokes.is_empty() {
                        points.push(nan);
                        points.extend(strokes);
                    }
                    if !edges.is_empty() {
                        fill_edges.push(nan);
                        fill_edges.extend(edges);
                    }
                    arrow_fill.extend(arrow_geom.arrow_fill);
                    arrow_parts.extend(arrow_geom.arrow_parts);
                    arrow_bases.extend(arrow_geom.arrow_bases);
                }
            }

            if !invisible && draws_landing(ml, root) {
                // Horizontal landing (dogleg) from the leader elbow (connection
                // point) toward the text side, along the leader root's stored
                // direction: for a rotated leader that is the angled baseline,
                // not world X. The text stands one landing gap past its end.
                let to = landing_end(ml, root, context_scale);
                points.push(nan);
                if !spline_root(ml, root) {
                    points.push(cp_f);
                }
                points.push(p3(&to));
                // A root landing on the text's other side than the first
                // root meets the text's far edge: it never runs on.
                let opposite_first = ml.context.leader_roots.first().is_some_and(|first| {
                    first.direction.x * root.direction.x + first.direction.y * root.direction.y
                        < 0.0
                });
                // Run on along the landing up to one gap short of a text that
                // stands farther.
                if let Some((text, placed)) = text
                    .as_ref()
                    .zip(placed.as_ref())
                    .filter(|_| ml.extend_leader_to_text && !opposite_first)
                {
                    let toward = toward_the_text(ml, root);
                    let reach = placed
                        .corners(placed.layout.block, 0.0)
                        .iter()
                        .map(|[x, y]| (x - to.x) * toward.x + (y - to.y) * toward.y)
                        .fold(f64::INFINITY, f64::min)
                        - text.landing_gap();
                    if reach > text.height * 1e-3 {
                        points.push(p3(&(to + toward * reach)));
                    }
                }
            }
        }

        // A leader ends at a closed arrowhead's base, not under it.
        crate::display::dim_geom::trim_lines_at_arrow_bases(&mut points, &arrow_bases);
        // The leader/arrow/dogleg wire goes out as a single WireModel. Text, frame,
        // and background fill (each with their own color) are appended as separate
        // WireModels so the renderer respects per-piece coloring.
        let mut wires: Vec<WireModel> = Vec::new();
        wires.push(WireModel {
            name: name.clone().into(),
            color: line_color,
            selected,
            line_weight_px: leader_lw_px,
            style: crate::display::wire_model::WireStyle {
                pattern_length: leader_pat_len,
                pattern: leader_pat,
                ..Default::default()
            }
            .into_optional(),
            geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                points: points.into(),
                key_vertices: key_verts,
                // fill_tris_low intentionally empty: this fill renders on the
                // top-level path, where consumers (face3d_gpu, xclip) treat a short
                // low half as all-zero, so it draws at f32 precision (sub-metre
                // error at UTM scale) — not a crash. Follow-up: double-single-split
                // via points_to_ds to match emit_wire's paired fill path.
                extras: crate::display::wire_model::WireExtras {
                    snap_pts,
                    tangent_geoms: tangents,
                    fill_tris: arrow_fill,
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        });

        if !fill_edges.is_empty() {
            wires.push(WireModel {
                name: name.clone().into(),
                color: line_color,
                selected,
                line_weight_px: 0.0,
                geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                    points: fill_edges.into(),
                    ..Default::default()
                }),
                ..Default::default()
            });
        }

        wires.extend(own_colour_arrow_wires(
            &arrow_parts,
            &name,
            selected,
            leader_lw_px,
            line_color[3],
            &|p| p.map(f64::from),
        ));

        let world_start = wires.len();
        let host = document::EntityType::MultiLeader(Box::new(world.clone()));
        for block_use in crate::scene::render_graph::entity_render_block_uses(document, &host, 1.0)
            .into_iter()
            .filter(|block_use| {
                block_use.active
                    && block_use.role == crate::scene::render_graph::BlockRole::MultiLeaderContent
            })
        {
            let expanded = crate::scene::convert::tess::expand_block_object(
                document,
                &block_use.insert,
                handle,
                selected,
                active_viewport,
                bg_color,
                1.0,
                annotation_scale_handle,
                block_cache,
                view_aabb,
                world_per_pixel,
                1.0,
                crate::scene::convert::tess::BlockObjectOptions {
                    scale_policy: block_use.scale_policy,
                    complex_lt_anno: Some(complex_lt_anno),
                    ..crate::scene::convert::tess::BlockObjectOptions::default()
                },
                display_options,
            );
            let style = expanded.style;
            wires.extend(expanded.wires);
            crate::scene::convert::insert_tess::append_insert_attribute_wires(
                &mut wires,
                document,
                &block_use.insert,
                handle,
                selected,
                style.color,
                style.pattern_length,
                style.pattern,
                style.line_weight_px,
                style.layer,
                style.layer_plottable,
                bg_color,
                expanded.is_xref,
                1.0,
                1.0,
                annotation_scale_handle,
                display_options,
            );
        }
        let world_wires = world_start..wires.len();

        // ── Text strokes / frame / background fill ──────────────────────────────
        if let Some((text, placed)) = text.as_ref().zip(placed.as_ref()) {
            let ctx = &ml.context;
            let layout = &placed.layout;
            let z = placed.insertion[2] as f32;

            {
                // SDF text: emit glyph quads instead of strokes (crisp at every
                // zoom, so no baseline/greek LOD). `layout_mtext` already placed
                // each run at its final position/rotation with a `GlyphRun`, so
                // this mirrors the top-level Text arm (anno = 1, origin as-is).
                // Base colour stays neutral — selection / hover recolouring is
                // done by the text-highlight overlay.
                // Colour 7 swaps white and black with what the text is drawn
                // on, as for a plain MTEXT: the mask behind it when it has
                // its own fill colour, the screen or sheet otherwise.
                let contrast = if ctx.background_mask_fill_on && !ctx.background_fill_enabled {
                    color_or_inherit(&ctx.background_fill_color, entity_color)
                } else {
                    bg_color
                };
                let adapt = |c: [f32; 4]| crate::scene::view::render::adapt_to_bg(c, contrast);
                let neutral = adapt(color_or_inherit(&ctx.text_color, entity_color));
                let mut sdf_verts: Vec<crate::display::text_vertex::TextVertex> = Vec::new();
                let mut sdf_by_layer: Vec<std::ops::Range<usize>> = Vec::new();
                // Run-less stroke groups are decoration geometry (underline /
                // overline / strike-through, stacked-fraction bars) — they have
                // no glyphs to replace them, so they must be drawn as lines.
                // Web runs that require bidi or joined-script shaping keep their
                // already shaped vector geometry because the per-glyph SDF path has no
                // cluster-position data.
                let mut deco_pts: Vec<[f32; 3]> = Vec::new();
                let mut deco_fill: Vec<[f32; 3]> = Vec::new();
                // Decoration of a run with an inline colour, in that colour:
                // (colour, `\C256;` run, strokes, fill).
                type Deco = ([f32; 3], bool, Vec<[f32; 3]>, Vec<[f32; 3]>);
                let mut coloured_deco: Vec<Deco> = Vec::new();
                let mut searchable: Vec<crate::display::wire_model::SearchableTextRun> =
                    Vec::new();
                {
                    for ts in &layout.strokes {
                        let is_shaped = ts.run().is_some_and(|r| {
                            crate::text::web_font::requires_shaping(&r.text)
                        });
                        if ts.run().is_none() || is_shaped {
                            let (pts, fill) = match ts.color.filter(|_| !selected) {
                                Some(color) => {
                                    let at = coloured_deco
                                        .iter()
                                        .position(|d| d.0 == color && d.1 == ts.by_layer)
                                        .unwrap_or_else(|| {
                                            coloured_deco.push((
                                                color,
                                                ts.by_layer,
                                                Vec::new(),
                                                Vec::new(),
                                            ));
                                            coloured_deco.len() - 1
                                        });
                                    let deco = &mut coloured_deco[at];
                                    (&mut deco.2, &mut deco.3)
                                }
                                None => (&mut deco_pts, &mut deco_fill),
                            };
                            let (strokes, fill_tris) = ts.outlines();
                            for stroke in strokes.iter() {
                                if stroke.len() < 2 {
                                    continue;
                                }
                                if !pts.is_empty() {
                                    pts.push([f32::NAN; 3]);
                                }
                                for &[x, y] in stroke {
                                    pts.push([ts.origin[0] as f32 + x, ts.origin[1] as f32 + y, z]);
                                }
                            }
                            for &[x, y] in fill_tris.iter() {
                                fill.push([ts.origin[0] as f32 + x, ts.origin[1] as f32 + y, z]);
                            }
                            continue;
                        }
                        let run = ts.run().unwrap();
                        let (quads, pen_adv) = crate::text::glyph_quads::layout_glyph_quads_shared(
                            run.height,
                            run.rotation,
                            run.width_factor,
                            run.oblique,
                            run.tracking,
                            &run.font,
                            run.bold,
                            &run.text,
                        );
                        // Inline `\C` / `\c` colour wins over the entity text
                        // colour, matching the top-level Text arm.
                        let gcolor = ts
                            .color
                            .map(|c| adapt([c[0], c[1], c[2], neutral[3]]))
                            .unwrap_or(neutral);
                        let first_vertex = sdf_verts.len();
                        crate::scene::pipeline::text_gpu::push_glyph_vertices(
                            &mut sdf_verts,
                            &quads,
                            [ts.origin[0], ts.origin[1], z as f64],
                            1.0,
                            gcolor,
                            0.0,
                        );
                        if ts.by_layer && sdf_verts.len() > first_vertex {
                            sdf_by_layer.push(first_vertex..sdf_verts.len());
                        }
                        {
                            use crate::display::wire_model::{
                                clean_searchable_text, SearchableTextRun,
                            };
                            let visible = clean_searchable_text(&run.text);
                            if !visible.is_empty() {
                                searchable.push(SearchableTextRun {
                                    text: visible,
                                    origin: [ts.origin[0], ts.origin[1], z as f64],
                                    height: run.height,
                                    rotation: run.rotation,
                                    color: gcolor,
                                    bold: run.bold,
                                    font: run.font.clone(),
                                    adv_width: pen_adv,
                                });
                            }
                        }
                    }
                }
                if !sdf_verts.is_empty() || !deco_pts.is_empty() || !deco_fill.is_empty() {
                    // Pick box from the glyph quads (f64 accumulate → f32).
                    let (mut nx, mut ny, mut xx, mut xy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                    for v in &sdf_verts {
                        let x = v.pos[0] as f64 + v.pos_low[0] as f64;
                        let y = v.pos[1] as f64 + v.pos_low[1] as f64;
                        nx = nx.min(x);
                        xx = xx.max(x);
                        ny = ny.min(y);
                        xy = xy.max(y);
                    }
                    for p in deco_pts.iter().filter(|p| p[0].is_finite()) {
                        nx = nx.min(p[0] as f64);
                        xx = xx.max(p[0] as f64);
                        ny = ny.min(p[1] as f64);
                        xy = xy.max(p[1] as f64);
                    }
                    for p in deco_fill.iter().filter(|p| p[0].is_finite()) {
                        nx = nx.min(p[0] as f64);
                        xx = xx.max(p[0] as f64);
                        ny = ny.min(p[1] as f64);
                        xy = xy.max(p[1] as f64);
                    }
                    wires.push(WireModel {
                        name: name.clone().into(),
                        color: neutral,
                        selected,
                        line_weight_px,
                        aabb: [nx as f32, ny as f32, xx as f32, xy as f32],
                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                            points: deco_pts.into(),
                            extras: crate::display::wire_model::WireExtras {
                                snap_pts: vec![(
                                    DVec3::from_array(placed.insertion),
                                    SnapHint::Node,
                                )],
                                text_verts: sdf_verts,
                                text_by_layer: sdf_by_layer,
                                searchable_text: searchable,
                                fill_tris: deco_fill,
                                ..Default::default()
                            }
                            .into_optional(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    });
                }
                for (color, by_layer, points, fill_tris) in coloured_deco {
                    let mut aabb = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
                    for p in points.iter().chain(&fill_tris).filter(|p| p[0].is_finite()) {
                        aabb = [
                            aabb[0].min(p[0]),
                            aabb[1].min(p[1]),
                            aabb[2].max(p[0]),
                            aabb[3].max(p[1]),
                        ];
                    }
                    wires.push(WireModel {
                        name: name.clone().into(),
                        color: adapt([color[0], color[1], color[2], neutral[3]]),
                        selected,
                        line_weight_px,
                        aabb,
                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                            points: points.into(),
                            extras: crate::display::wire_model::WireExtras {
                                strokes_by_layer: by_layer,
                                fill_tris,
                                ..Default::default()
                            }
                            .into_optional(),
                            ..Default::default()
                        }),
                        ..WireModel::default()
                    });
                }
            }

            // Underline attachments: the leader visually continues under the
            // text, in its own colour, weight and linetype.
            if let Some(rule) = placed.rule {
                let pts = rule.map(|[x, y]| [x as f32, y as f32, z]).to_vec();
                wires.push(WireModel {
                    name: name.clone().into(),
                    color: line_color,
                    selected,
                    line_weight_px: leader_lw_px,
                    style: crate::display::wire_model::WireStyle {
                        pattern_length: leader_pat_len,
                        pattern: leader_pat,
                        ..Default::default()
                    }
                    .into_optional(),
                    geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                        points: pts.into(),
                        ..Default::default()
                    }),
                    ..Default::default()
                });
            }

            // Text frame / background-fill rectangle in local frame, then rotated to WCS.
            if ml.text_frame || ctx.background_mask_fill_on {
                let corners_at = |covered: [f32; 4], pad: f64| {
                    placed
                        .corners(covered, pad)
                        .map(|[x, y]| [x as f32, y as f32, z])
                };

                // Background fill — emit two triangles; renders under the text strokes.
                // Code 292 (`background_mask_fill_on`) switches the fill on;
                // code 291 (`background_fill_enabled`) only picks the drawing
                // background over the stored fill colour.
                if ctx.background_mask_fill_on {
                    let mut fill_color = if selected {
                        line_color
                    } else if ctx.background_fill_enabled {
                        bg_color
                    } else {
                        color_or_inherit(&ctx.background_fill_color, entity_color)
                    };
                    fill_color[3] *= (1.0
                        - ctx.background_transparency.clamp(0, 90) as f32 / 100.0)
                        .clamp(0.1, 1.0);
                    // The background mask covers what that of an MTEXT does,
                    // grown by its border offset factor (code 141).
                    let border = (ctx.background_scale_factor - 1.0).max(0.0) * text.height;
                    let fill_tris: Vec<[f32; 3]> = layout
                        .background
                        .iter()
                        .map(|covered| corners_at(*covered, border))
                        .flat_map(|[a, b, c, d]| [a, b, c, a, c, d])
                        .collect();
                    wires.push(WireModel {
                        bg_adapt: (!selected && ctx.background_fill_enabled).then(|| {
                            Box::new(crate::display::wire_model::BgAdaptInputs {
                                raw_color: fill_color,
                                canvas_color: true,
                                preserve_color: true,
                                ..Default::default()
                            })
                        }),
                        name: name.clone().into(),
                        color: fill_color,
                        selected,
                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                            extras: crate::display::wire_model::WireExtras {
                                fill_tris,
                                ..Default::default()
                            }
                            .into_optional(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    });
                }

                // Text frame — closed rectangle in the colour and the weight
                // of the leader (measured). It stands the landing gap off the
                // text, as EXPLODE leaves it.
                if ml.text_frame {
                    let [a, b, c, d] = corners_at(layout.block, text.landing_gap());
                    let frame_points: Vec<[f32; 3]> = vec![a, b, c, d, a];
                    wires.push(WireModel {
                        name: name.into(),
                        color: line_color,
                        selected,
                        line_weight_px: leader_lw_px,
                        geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                            points: frame_points.into(),
                            ..Default::default()
                        }),
                        ..Default::default()
                    });
                }
            }
        }

        (wires, world_wires)
    }
}
