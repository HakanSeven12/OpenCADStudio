//! How a multileader draws: leaders, landing, arrowheads, its text or block
//! content and frame, in the scale and viewport it is shown in.

use document::entities::multileader::{LeaderLine, LeaderRoot, MultiLeaderAnnotContext};
use document::entities::MultiLeader;

use crate::entities::multileader::*;
use crate::entities::multileader_plane::{level_in, own_plane};
use crate::entities::multileader_text::{LeaderText, PlacedText};
use crate::entities::transform::WorkingPlane;
use crate::display::render_entity::{GlyphRun, TextStroke};
use crate::display::wire_model::{
    clean_searchable_text, SearchableTextRun, SnapHint, TangentGeom, WireGeom, WireModel,
};
use crate::scene::convert::tessellate::{
    append_arrow, arrow_from_block, color_or_inherit, own_colour_arrow_wires, ArrowKind, ArrowPart,
    DimGeom, WireDraw,
};
use document::entities::MultiLeaderPathType;
use glam::{DVec3, Vec3};

/// Where the block content of a MULTILEADER is expanded for.
#[derive(Clone, Copy)]
pub struct LeaderSite<'a> {
    pub active_viewport: Option<document::Handle>,
    pub block_cache: Option<&'a crate::scene::cache::block_cache::BlockCache>,
    pub view_aabb: Option<[f32; 4]>,
    /// The ratio a member's complex linetype bakes in.
    pub complex_lt_anno: f32,
}

impl Default for LeaderSite<'_> {
    fn default() -> Self {
        Self { active_viewport: None, block_cache: None, view_aabb: None, complex_lt_anno: 1.0 }
    }
}

/// Per-entity tessellation entry for `MultiLeader`. Returns multiple
/// `WireModel`s (leader/dogleg + arrow fill, optional block content,
/// text strokes, frame, background fill) so each piece can carry its
/// own colour.
pub trait MultiLeaderTess {
    fn tessellate(
        &self,
        document: &document::Document,
        handle: document::Handle,
        draw: WireDraw,
        site: LeaderSite<'_>,
    ) -> Vec<crate::display::wire_model::WireModel>;
}

impl MultiLeaderTess for MultiLeader {
    fn tessellate(
        &self,
        document: &document::Document,
        handle: document::Handle,
        draw: WireDraw,
        site: LeaderSite<'_>,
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
        // that plane is level, and its wires are stood up afterwards.
        let stands = own_plane(self);
        if let Some(plane) = stands {
            level_in(&mut local, plane);
        }
        let (mut wires, world_wires) = local.tessellate_in_frame(
            self,
            document,
            handle,
            draw,
            site,
        );
        for (i, wire) in wires.iter_mut().enumerate() {
            if !world_wires.contains(&i) {
                if let Some(plane) = stands {
                    stand_wire_up(wire, plane);
                }
                lift_wire_to_world(wire, origin);
            }
        }
        wires
    }
}

/// Take a wire that was laid out level to `plane`, about the origin both share.
pub(super) fn stand_wire_up(
    w: &mut crate::display::wire_model::WireModel,
    plane: WorkingPlane,
) {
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
    w.map_text_layout(&stand);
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
                    for (value, shift) in p.iter_mut().zip(origin) {
                        *value = (*value as f64 + shift) as f32;
                    }
                }
            }
        }
        for run in &mut extras.searchable_text {
            for (value, shift) in run.origin.iter_mut().zip(origin) {
                *value += shift;
            }
        }
    }
    for v in &mut w.key_vertices {
        for k in 0..3 {
            v[k] += origin[k];
        }
    }
}

/// What the wires of one multileader carry: its name and the pen of its
/// leader lines.
#[derive(Clone, Copy)]
struct LeaderPen<'a> {
    name: &'a str,
    selected: bool,
    color: [f32; 4],
    line_weight_px: f32,
    /// The length of the dash pattern and the pattern.
    dashes: (f32, [f32; 8]),
}

impl<'a> LeaderPen<'a> {
    fn of(
        ml: &MultiLeader,
        document: &document::Document,
        name: &'a str,
        selected: bool,
        entity_color: [f32; 4],
        line_weight_px: f32,
    ) -> Self {
        // line_color falls back to the entity colour when the MultiLeader's own
        // colour is ByBlock/ByLayer; otherwise the leader uses its stored hue.
        let color = if selected {
            WireModel::SELECTED
        } else {
            color_or_inherit(&ml.line_color, entity_color)
        };
        // ml.line_weight is the leader-line weight override. Negative codes
        // (ByLayer/ByBlock/Default) fall through to the entity's already-resolved
        // pixel width.
        let line_weight_px = match ml.line_weight {
            document::types::LineWeight::Value(v) if v >= 0 => (v as f32 / 100.0) * (96.0 / 25.4),
            _ => line_weight_px,
        };
        // ml.line_type_handle — resolve via line_types table by handle and apply
        // the resulting dash pattern to the leader wire.
        let lt_scale = document.header.linetype_scale as f32 * ml.common.linetype_scale as f32;
        let dashes = match ml.line_type_handle {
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
        Self {
            name,
            selected,
            color,
            line_weight_px,
            dashes,
        }
    }

    /// A line in the leader's own colour, weight and linetype.
    fn dashed_wire(self, geom: WireGeom) -> WireModel {
        let (pattern_length, pattern) = self.dashes;
        WireModel {
            style: crate::display::wire_model::WireStyle {
                pattern_length,
                pattern,
                ..Default::default()
            }
            .into_optional(),
            ..self.solid_wire(self.line_weight_px, geom)
        }
    }

    fn solid_wire(self, line_weight_px: f32, geom: WireGeom) -> WireModel {
        WireModel {
            name: self.name.into(),
            color: self.color,
            selected: self.selected,
            line_weight_px,
            geom: std::sync::Arc::new(geom),
            ..Default::default()
        }
    }
}

fn p3(v: &document::types::Vector3) -> [f32; 3] {
    [(v.x) as f32, (v.y) as f32, (v.z) as f32]
}

/// How much larger the sizes a context stores are shown at `anno_scale`.
fn context_scale_correction(
    ml: &MultiLeader,
    document: &document::Document,
    anno_scale: f32,
) -> f32 {
    let annotative = crate::entities::annotative::mleader_is_annotative(document, ml);

    // Context sizes are resolved at their stored annotation scale.
    let stored_context_scale = ml.context.scale_factor as f32;

    // An annotative MLEADER ignores its overall scale (greyed out in the
    // properties panel); only the annotation scale resizes the context.
    if annotative && stored_context_scale.abs() > 1.0e-12 {
        let correction = anno_scale / stored_context_scale;

        if correction.is_finite() && correction > 0.0 {
            correction
        } else {
            1.0
        }
    } else {
        1.0
    }
}

const NAN: [f32; 3] = [f32::NAN; 3];

/// The leader lines of a multileader with their arrowheads and landings.
#[derive(Default)]
struct LeaderLines {
    points: Vec<[f32; 3]>,
    key_verts: Vec<[f64; 3]>,
    snap_pts: Vec<(DVec3, SnapHint)>,
    tangents: Vec<TangentGeom>,
    arrow_fill: Vec<[f32; 3]>,
    /// The frame of a filled arrowhead: a wire of its own, without weight.
    fill_edges: Vec<[f32; 3]>,
    arrow_parts: Vec<ArrowPart>,
    arrow_bases: Vec<(Vec3, Vec3)>,
}

impl LeaderLines {
    /// The leaders of `ml`, `context_scale_correction` being how much larger
    /// its sizes are shown than its context stores them.
    fn of(
        ml: &MultiLeader,
        document: &document::Document,
        context_scale_correction: f32,
        content: Option<(&LeaderText<'_>, &PlacedText)>,
    ) -> Self {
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

        let mut lines = Self::default();
        let mut first = true;
        let context_scale = f64::from(context_scale_correction);

        for root in &ml.context.leader_roots {
            let end = leader_end(ml, root, context_scale);
            lines
                .snap_pts
                .push((Vec3::from(p3(&end)).as_dvec3(), SnapHint::Node));

            for line in &root.lines {
                let Some(tip) = line.points.first() else {
                    continue;
                };
                let mut curve_start: Option<[f64; 3]> = None;

                if !invisible {
                    if !first {
                        lines.points.push(NAN);
                    }
                    first = false;
                    curve_start = lines.add_line(ml, root, line, &end, context_scale);
                }

                // A leader of type None draws neither its arrowhead nor its
                // landing: only the content shows.
                // As a leader's, the arrowhead is left off when it is longer
                // than the first segment it would sit on (#5213).
                let first_segment = {
                    let next = line.points.get(1).copied().unwrap_or(end);
                    (next.x - tip.x).hypot(next.y - tip.y) as f32
                };
                if draw_arrow && !invisible && arrow_size <= first_segment {
                    // A curve leaves the tip along its own first step.
                    let next = match curve_start {
                        Some([x, y, _]) => [x, y],
                        None => {
                            let next = line.points.get(1).copied().unwrap_or(end);
                            [next.x, next.y]
                        }
                    };
                    lines.add_arrowhead(tip, next, &arrow_kind);
                }
            }

            if !invisible && draws_landing(ml, root) {
                lines.add_landing(ml, root, context_scale, content);
            }
        }
        lines
    }

    /// Draw a leader line up to `end`. Gives the second point of a curve,
    /// the one its arrowhead lies along.
    fn add_line(
        &mut self,
        ml: &MultiLeader,
        root: &LeaderRoot,
        line: &LeaderLine,
        end: &document::types::Vector3,
        context_scale: f64,
    ) -> Option<[f64; 3]> {
        let end_f = p3(end);
        let mut curve_start: Option<[f64; 3]> = None;
        let mut ctrl: Vec<[f32; 3]> = line.points.iter().map(p3).collect();
        let last_f = *ctrl.last().unwrap_or(&end_f);
        let dist =
            ((last_f[0] - end_f[0]).powi(2) + (last_f[1] - end_f[1]).powi(2)).sqrt();
        if dist > 1e-9 {
            ctrl.push(end_f);
        }
        for &c in &ctrl {
            self.key_verts.push([c[0] as f64, c[1] as f64, c[2] as f64]);
            self.snap_pts.push((Vec3::from(c).as_dvec3(), SnapHint::Node));
        }

        if line_path_type(ml, line) == MultiLeaderPathType::Spline && ctrl.len() >= 2 {
            let mut ctrl_f64: Vec<[f64; 3]> = ctrl
                .iter()
                .map(|c| [c[0] as f64, c[1] as f64, c[2] as f64])
                .collect();
            // The curve runs on to the landing's text end; it has
            // no separate landing.
            if let Some(last) =
                ctrl_f64.last_mut().filter(|_| draws_landing(ml, root))
            {
                let to = landing_end(ml, root, context_scale);
                *last = [to.x, to.y, to.z];
            }
            let landing = toward_the_text(ml, root);
            let curve = spline_into_landing(&ctrl_f64, [landing.x, landing.y]);
            curve_start = curve.get(1).copied();
            for pt in curve {
                self.points.push([pt[0] as f32, pt[1] as f32, pt[2] as f32]);
            }
        } else {
            for &c in &ctrl {
                self.points.push(c);
            }
        }
        for i in 0..ctrl.len().saturating_sub(1) {
            self.tangents.push(TangentGeom::Line {
                p1: ctrl[i],
                p2: ctrl[i + 1],
            });
        }
        curve_start
    }

    /// Put the arrowhead at `tip`, along the way to `next`.
    fn add_arrowhead(
        &mut self,
        tip: &document::types::Vector3,
        next: [f64; 2],
        arrow_kind: &ArrowKind,
    ) {
        let tip_f = p3(tip);
        let dx = (next[0] - tip.x) as f32;
        let dy = (next[1] - tip.y) as f32;
        let dl = (dx * dx + dy * dy).sqrt().max(1e-9);
        let dir = Vec3::new(dx / dl, dy / dl, 0.0);
        let tip_v = Vec3::new(tip_f[0], tip_f[1], tip_f[2]);
        // Reuse the dim/leader arrow emitter so MultiLeader's arrow
        // matches the block referenced by arrowhead_handle.
        let mut arrow_geom = DimGeom::new();
        append_arrow(&mut arrow_geom, tip_v, dir, arrow_kind);
        let (edges, strokes) = crate::display::dim_geom::split_fill_edges(
            &arrow_geom.dim_lines,
            &arrow_geom.arrow_fill,
        );
        if !strokes.is_empty() {
            self.points.push(NAN);
            self.points.extend(strokes);
        }
        if !edges.is_empty() {
            self.fill_edges.push(NAN);
            self.fill_edges.extend(edges);
        }
        self.arrow_fill.extend(arrow_geom.arrow_fill);
        self.arrow_parts.extend(arrow_geom.arrow_parts);
        self.arrow_bases.extend(arrow_geom.arrow_bases);
    }

    /// Draw the landing of `root`.
    fn add_landing(
        &mut self,
        ml: &MultiLeader,
        root: &LeaderRoot,
        context_scale: f64,
        content: Option<(&LeaderText<'_>, &PlacedText)>,
    ) {
        // Horizontal landing (dogleg) from the leader elbow (connection
        // point) toward the text side, along the leader root's stored
        // direction: for a rotated leader that is the angled baseline,
        // not world X. The text stands one landing gap past its end.
        let to = landing_end(ml, root, context_scale);
        self.points.push(NAN);
        if !spline_root(ml, root) {
            self.points.push(p3(&root.connection_point));
        }
        self.points.push(p3(&to));
        // A root landing on the text's other side than the first
        // root meets the text's far edge: it never runs on.
        let opposite_first = ml.context.leader_roots.first().is_some_and(|first| {
            first.direction.x * root.direction.x + first.direction.y * root.direction.y
                < 0.0
        });
        // Run on along the landing up to one gap short of a text that
        // stands farther.
        if let Some((text, placed)) = content.filter(|_| ml.extend_leader_to_text && !opposite_first) {
            let toward = toward_the_text(ml, root);
            let reach = placed
                .corners(placed.layout.block, 0.0)
                .iter()
                .map(|[x, y]| (x - to.x) * toward.x + (y - to.y) * toward.y)
                .fold(f64::INFINITY, f64::min)
                - text.landing_gap();
            if reach > text.height * 1e-3 {
                self.points.push(p3(&(to + toward * reach)));
            }
        }
    }

    fn into_wires(mut self, pen: LeaderPen<'_>) -> Vec<WireModel> {
        // A leader ends at a closed arrowhead's base, not under it.
        crate::display::dim_geom::trim_lines_at_arrow_bases(&mut self.points, &self.arrow_bases);
        // The leader/arrow/dogleg wire goes out as a single WireModel. Text, frame,
        // and background fill (each with their own color) are appended as separate
        // WireModels so the renderer respects per-piece coloring.
        let mut wires = vec![pen.dashed_wire(WireGeom {
            points: self.points.into(),
            key_vertices: self.key_verts,
            // fill_tris_low intentionally empty: this fill renders on the
            // top-level path, where consumers (face3d_gpu, xclip) treat a short
            // low half as all-zero, so it draws at f32 precision (sub-metre
            // error at UTM scale) — not a crash. Follow-up: double-single-split
            // via points_to_ds to match emit_wire's paired fill path.
            extras: crate::display::wire_model::WireExtras {
                snap_pts: self.snap_pts,
                tangent_geoms: self.tangents,
                fill_tris: self.arrow_fill,
                ..Default::default()
            }
            .into_optional(),
            ..Default::default()
        })];

        if !self.fill_edges.is_empty() {
            wires.push(pen.solid_wire(
                0.0,
                WireGeom {
                    points: self.fill_edges.into(),
                    ..Default::default()
                },
            ));
        }

        wires.extend(own_colour_arrow_wires(
            &self.arrow_parts,
            pen.name,
            pen.selected,
            pen.line_weight_px,
            pen.color[3],
            &|p| p.map(f64::from),
        ));
        wires
    }
}

/// Decoration of a run with an inline colour, in that colour.
struct ColouredDeco {
    color: [f32; 3],
    /// A `\C256;` run.
    by_layer: bool,
    strokes: Vec<[f32; 3]>,
    fill: Vec<[f32; 3]>,
}

/// How the text of a multileader is coloured.
#[derive(Clone, Copy)]
struct TextInk {
    /// What the text is drawn on.
    contrast: [f32; 4],
    neutral: [f32; 4],
}

impl TextInk {
    fn of(ctx: &MultiLeaderAnnotContext, entity_color: [f32; 4], bg_color: [f32; 4]) -> Self {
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
        let color = color_or_inherit(&ctx.text_color, entity_color);
        let neutral = crate::scene::view::render::adapt_to_bg(color, contrast);
        Self { contrast, neutral }
    }

    /// An inline colour with the transparency of the text.
    fn inline(self, c: [f32; 3]) -> [f32; 4] {
        crate::scene::view::render::adapt_to_bg([c[0], c[1], c[2], self.neutral[3]], self.contrast)
    }
}

/// The glyphs and the decoration strokes of a multileader's text.
#[derive(Default)]
struct TextParts {
    sdf_verts: Vec<crate::display::text_vertex::TextVertex>,
    sdf_by_layer: Vec<std::ops::Range<usize>>,
    deco_pts: Vec<[f32; 3]>,
    deco_fill: Vec<[f32; 3]>,
    coloured_deco: Vec<ColouredDeco>,
    searchable: Vec<SearchableTextRun>,
}

impl TextParts {
    /// SDF text: emit glyph quads instead of strokes (crisp at every
    /// zoom, so no baseline/greek LOD). `layout_mtext` already placed
    /// each run at its final position/rotation with a `GlyphRun`, so
    /// this mirrors the top-level Text arm (anno = 1, origin as-is).
    fn of(strokes: &[TextStroke], z: f32, ink: TextInk, selected: bool) -> Self {
        let mut parts = Self::default();
        for ts in strokes {
            // Run-less stroke groups are decoration geometry (underline /
            // overline / strike-through, stacked-fraction bars) — they have
            // no glyphs to replace them, so they must be drawn as lines.
            // Web runs that require bidi or joined-script shaping keep their
            // already shaped vector geometry because the per-glyph SDF path has no
            // cluster-position data.
            match ts
                .run()
                .filter(|r| !crate::text::web_font::requires_shaping(&r.text))
            {
                Some(run) => parts.add_glyphs(ts, run, z, ink),
                None => parts.add_strokes(ts, z, selected),
            }
        }
        parts
    }

    fn add_strokes(&mut self, ts: &TextStroke, z: f32, selected: bool) {
        let (pts, fill) = match ts.color.filter(|_| !selected) {
            Some(color) => {
                let at = self
                    .coloured_deco
                    .iter()
                    .position(|d| d.color == color && d.by_layer == ts.by_layer)
                    .unwrap_or_else(|| {
                        self.coloured_deco.push(ColouredDeco {
                            color,
                            by_layer: ts.by_layer,
                            strokes: Vec::new(),
                            fill: Vec::new(),
                        });
                        self.coloured_deco.len() - 1
                    });
                let deco = &mut self.coloured_deco[at];
                (&mut deco.strokes, &mut deco.fill)
            }
            None => (&mut self.deco_pts, &mut self.deco_fill),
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
    }

    fn add_glyphs(&mut self, ts: &TextStroke, run: &GlyphRun, z: f32, ink: TextInk) {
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
            .map(|c| ink.inline(c))
            .unwrap_or(ink.neutral);
        let first_vertex = self.sdf_verts.len();
        crate::scene::pipeline::text_gpu::push_glyph_vertices(
            &mut self.sdf_verts,
            &quads,
            [ts.origin[0], ts.origin[1], z as f64],
            1.0,
            gcolor,
            0.0,
        );
        if ts.by_layer && self.sdf_verts.len() > first_vertex {
            self.sdf_by_layer.push(first_vertex..self.sdf_verts.len());
        }
        let visible = clean_searchable_text(&run.text);
        if !visible.is_empty() {
            let adv_width = crate::text::glyph_quads::written_advance(run, &visible, pen_adv);
            self.searchable.push(SearchableTextRun {
                text: visible,
                origin: [ts.origin[0], ts.origin[1], z as f64],
                height: run.height,
                rotation: run.rotation,
                color: gcolor,
                bold: run.bold,
                font: run.font.clone(),
                adv_width,
                shear: run.oblique.tan(),
                mirrored: false,
            });
        }
    }

    /// `position` is where the text is inserted.
    fn into_wires(
        self,
        pen: LeaderPen<'_>,
        line_weight_px: f32,
        ink: TextInk,
        position: [f64; 3],
    ) -> Vec<WireModel> {
        let Self {
            sdf_verts,
            sdf_by_layer,
            deco_pts,
            deco_fill,
            coloured_deco,
            searchable,
        } = self;
        let mut wires = Vec::new();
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
                name: pen.name.into(),
                color: ink.neutral,
                selected: pen.selected,
                line_weight_px,
                aabb: [nx as f32, ny as f32, xx as f32, xy as f32],
                geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                    points: deco_pts.into(),
                    extras: crate::display::wire_model::WireExtras {
                        snap_pts: vec![(
                            DVec3::from_array(position),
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
        for deco in coloured_deco {
            let mut aabb = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for p in deco.strokes.iter().chain(&deco.fill).filter(|p| p[0].is_finite()) {
                aabb = [
                    aabb[0].min(p[0]),
                    aabb[1].min(p[1]),
                    aabb[2].max(p[0]),
                    aabb[3].max(p[1]),
                ];
            }
            wires.push(WireModel {
                name: pen.name.into(),
                color: ink.inline(deco.color),
                selected: pen.selected,
                line_weight_px,
                aabb,
                geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                    points: deco.strokes.into(),
                    extras: crate::display::wire_model::WireExtras {
                        strokes_by_layer: deco.by_layer,
                        fill_tris: deco.fill,
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                }),
                ..WireModel::default()
            });
        }
        wires
    }
}

/// The fill behind the text and its frame.
fn text_box_wires(
    ml: &MultiLeader,
    text: &LeaderText<'_>,
    placed: &PlacedText,
    pen: LeaderPen<'_>,
    entity_color: [f32; 4],
    bg_color: [f32; 4],
) -> Vec<WireModel> {
    let ctx = &ml.context;
    let layout = &placed.layout;
    let z = placed.insertion[2] as f32;
    let mut wires = Vec::new();
    // Text frame / background-fill rectangle in local frame, then rotated to WCS.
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
        let mut fill_color = if pen.selected {
            pen.color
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
            bg_adapt: (!pen.selected && ctx.background_fill_enabled).then(|| {
                Box::new(crate::display::wire_model::BgAdaptInputs {
                    raw_color: fill_color,
                    canvas_color: true,
                    preserve_color: true,
                    ..Default::default()
                })
            }),
            name: pen.name.into(),
            color: fill_color,
            selected: pen.selected,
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
        wires.push(pen.solid_wire(
            pen.line_weight_px,
            WireGeom {
                points: frame_points.into(),
                ..Default::default()
            },
        ));
    }
    wires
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
        draw: WireDraw,
        site: LeaderSite<'_>,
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
        draw: WireDraw,
        site: LeaderSite<'_>,
    ) -> (
        Vec<crate::display::wire_model::WireModel>,
        std::ops::Range<usize>,
    ) {
        let WireDraw {
            selected,
            color: entity_color,
            line_weight_px,
            anno_scale,
            annotation_scale_handle,
            world_per_pixel,
            bg_color,
            display_options,
            ..
        } = draw;
        let LeaderSite { active_viewport, block_cache, view_aabb, complex_lt_anno } = site;
        let ml = self;
        let name = handle.value().to_string();
        let pen = LeaderPen::of(ml, document, &name, selected, entity_color, line_weight_px);

        // ── Scaling ──────────────────────────────────────────────────────────────
        let context_scale_correction = context_scale_correction(ml, document, anno_scale);

        let text = LeaderText::shown(ml, document, f64::from(anno_scale));
        let placed = text.as_ref().map(LeaderText::placed);
        let content = text.as_ref().zip(placed.as_ref());

        let lines = LeaderLines::of(ml, document, context_scale_correction, content);
        let mut wires = lines.into_wires(pen);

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
                &crate::scene::cache::block_cache::InsertDraw {
                    selected,
                    is_xref: expanded.is_xref,
                    display_options,
                    ..crate::scene::cache::block_cache::InsertDraw::new(style, bg_color)
                },
                annotation_scale_handle,
            );
        }
        let world_wires = world_start..wires.len();

        // ── Text strokes / frame / background fill ──────────────────────────────
        if let Some((text, placed)) = content {
            let z = placed.insertion[2] as f32;
            let ink = TextInk::of(&ml.context, entity_color, bg_color);
            let parts = TextParts::of(&placed.layout.strokes, z, ink, selected);
            wires.extend(parts.into_wires(pen, line_weight_px, ink, placed.insertion));

            // Underline attachments: the leader visually continues under the
            // text, in its own colour, weight and linetype.
            if let Some(rule) = placed.rule {
                let pts = rule.map(|[x, y]| [x as f32, y as f32, z]).to_vec();
                wires.push(pen.dashed_wire(WireGeom {
                    points: pts.into(),
                    ..Default::default()
                }));
            }

            wires.extend(text_box_wires(ml, text, placed, pen, entity_color, bg_color));
        }

        (wires, world_wires)
    }
}
