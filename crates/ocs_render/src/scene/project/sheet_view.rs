//! The model as a viewport of a sheet shows it: its wires laid flat on the
//! page and cut at the edges of the viewport.

use super::*;
use crate::scene::pipeline::text_gpu::TextVertex;

/// A viewport's view of the model and its place on the sheet.
struct SheetView {
    /// The left, bottom, right and top edge on the sheet.
    rect: [f32; 4],
    /// The height the flat wires lie at.
    z: f32,
    center: [f64; 2],
    /// Paper units per model unit.
    scale: f32,
    /// Wire patterns stay in their base model units. Projection
    /// normally scales them with the geometry; PSLTSCALE instead
    /// keeps dash sizes constant in paper units (the on-screen path
    /// applies the same factor through its viewport uniform).
    dash_scale: f32,
    /// The point the view looks at.
    target: glam::DVec3,
    right: glam::DVec3,
    up: glam::DVec3,
    /// Towards the eye.
    forward: glam::DVec3,
    /// The model height shown.
    view_height: f64,
    /// How far the eye is from the target plane, in a perspective.
    eye: Option<f64>,
    /// The depths between which things are in sight: the back and the front.
    depths: [f64; 2],
    plot: bool,
    page_bg: [f32; 4],
    /// The outline of a viewport of another shape than a rectangle, for a plot.
    plot_clip: Option<std::sync::Arc<[[f64; 2]]>>,
    /// The four edges as an outline.
    border: std::sync::Arc<[[f64; 2]]>,
}

/// A wire's line laid flat, before the viewport's edges cut it.
struct FlatLine {
    points: Vec<[f32; 3]>,
    /// The planes of the view cut it.
    depth_clipped: bool,
    /// Half its width on the sheet, which a plot cuts it outside the edges by.
    half_width: f32,
    /// The length of the whole line, where its dashes are given by stations.
    source_length: Option<f32>,
}

impl SheetView {
    /// Project one ABSOLUTE-WCS model point (f64) onto the paper sheet.
    /// Shared by the polyline points, snap points and key vertices so the
    /// hit-test / snap geometry lands in the same paper frame the wire is
    /// drawn in — otherwise snaps and the click-AABB stay in model (UTM)
    /// space and the cursor never reaches them.
    fn place(&self, [ax, ay, az]: [f64; 3]) -> [f64; 3] {
        let mp_x = ax - self.target.x;
        let mp_y = ay - self.target.y;
        let mp_z = az - self.target.z;
        let u = mp_x * self.right.x + mp_y * self.right.y + mp_z * self.right.z;
        let v = mp_x * self.up.x + mp_y * self.up.y + mp_z * self.up.z;
        let [pcx, pcy] = self.center;
        let scale = f64::from(self.scale);
        if let Some(eye) = self.eye {
            let d_vd = mp_x * self.forward.x + mp_y * self.forward.y + mp_z * self.forward.z;
            let fwd = eye - d_vd;
            if fwd <= 0.001 {
                return [f64::NAN; 3];
            }
            let factor = eye / fwd;
            [pcx + u * factor * scale, pcy + v * factor * scale, f64::from(self.z)]
        } else {
            [pcx + u * scale, pcy + v * scale, f64::from(self.z)]
        }
    }

    fn flat(&self, at: [f64; 3]) -> [f32; 3] {
        self.place(at).map(|v| v as f32)
    }

    fn flat_or_gap(&self, at: glam::DVec3) -> [f32; 3] {
        match at.is_finite() {
            true => self.flat(at.to_array()),
            false => [f32::NAN; 3],
        }
    }

    fn holds(&self, x: f32, y: f32) -> bool {
        let [vp_x0, vp_y0, vp_x1, vp_y1] = self.rect;
        x >= vp_x0 && x <= vp_x1 && y >= vp_y0 && y <= vp_y1
    }

    /// DVIEW Clip: depth toward the eye from the target, kept between
    /// the back and front planes the viewport switches on — the cut the
    /// screen makes with its near/far planes.
    fn depth_of(&self, p: glam::DVec3) -> f64 {
        (p.x - self.target.x) * self.forward.x
            + (p.y - self.target.y) * self.forward.y
            + (p.z - self.target.z) * self.forward.z
    }

    fn out_of_depth(&self, (at, depth): &(glam::DVec3, f64)) -> bool {
        let [back, front] = self.depths;
        at.is_finite() && (*depth < back || *depth > front)
    }

    /// The model height shown at the depth of a wire's point marker.
    fn marker_view_height(&self, wire: &WireModel) -> f64 {
        match (wire.point_marker.as_deref(), self.eye) {
            (Some(marker), Some(eye)) => {
                let depth = self.depth_of(marker.origin);
                self.view_height * (eye - depth).max(0.001) / eye.max(0.001)
            }
            _ => self.view_height,
        }
    }

    fn flat_line(&self, wire: &WireModel) -> FlatLine {
        let marker_view_height = self.marker_view_height(wire);
        let [back, front] = self.depths;
        let placed: Vec<(glam::DVec3, f64)> = wire
            .points
            .iter()
            .enumerate()
            .map(|(pi, &[mx, my, mz])| {
                if mx.is_nan() || my.is_nan() || mz.is_nan() {
                    return (glam::DVec3::NAN, 0.0);
                }
                let point = wire.point_world(pi, marker_view_height);
                (point, self.depth_of(point))
            })
            .collect();
        let depth_clipped = placed.iter().any(|at| self.out_of_depth(at));
        let points: Vec<[f32; 3]> = match depth_clipped {
            true => {
                let cut = clip_polyline_to_depth(&placed, back, front);
                cut.into_iter().map(|at| self.flat_or_gap(at)).collect()
            }
            false => placed.iter().map(|(at, _)| self.flat_or_gap(*at)).collect(),
        };
        // A band is as wide as its drawing says, so on a plot it is cut
        // half its width past the border, where the end of the cut no
        // longer shows.
        let half_width = if self.plot && wire.world_width > 0.0 {
            let widest = wire.taper_widths.iter().copied().fold(wire.world_width, f32::max);
            widest * self.scale * 0.5
        } else {
            0.0
        };
        let stationed = !depth_clipped && wire.pattern_stations.len() > wire.points.len();
        let source_length = stationed.then(|| wire.pattern_stations[wire.points.len()]);
        FlatLine { points, depth_clipped, half_width, source_length }
    }

    /// The part of `line` inside the edges, with one value a point (a station,
    /// a width) cut along.
    fn cut_at_edges(&self, line: &FlatLine, values: Option<&[f32]>) -> (Vec<[f32; 3]>, Vec<f32>) {
        let [vp_x0, vp_y0, vp_x1, vp_y1] = self.rect;
        let half_width = line.half_width;
        clip_polyline_to_rect(
            &line.points,
            values,
            vp_x0 - half_width,
            vp_y0 - half_width,
            vp_x1 + half_width,
            vp_y1 + half_width,
            self.z,
        )
    }

    /// The glyphs of a wire on the sheet, and whether one reaches over an edge.
    ///
    /// SDF glyph quads ride `text_verts` in absolute WCS, so they need
    /// the same projection the points get — a bare clone leaves the
    /// text at model (UTM) coordinates while its own dimension lines
    /// move to the sheet, putting the glyphs kilometres off the page
    /// (issue #385 for layout plots). A glyph can't be split at the
    /// viewport border: the screen culls it on the quad's centroid,
    /// a plot keeps every glyph that reaches into the viewport and
    /// has the wire clipped to the border.
    fn flat_glyphs(&self, wire: &WireModel) -> (Vec<TextVertex>, bool) {
        let [vp_x0, vp_y0, vp_x1, vp_y1] = self.rect;
        let mut overhangs = false;
        let glyphs = if wire.text_verts.is_empty() {
            Vec::new()
        } else {
            model::wire_model::map_text_verts(&wire.text_verts, |x, y, z| {
                let p = self.flat([x, y, z]);
                (p[0] as f64, p[1] as f64, p[2] as f64)
            })
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|quad| {
                if self.plot {
                    let corner = |v: &TextVertex| {
                        [v.pos[0] + v.pos_low[0], v.pos[1] + v.pos_low[1]]
                    };
                    let (min, max) = quad.iter().map(corner).fold(
                        ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]),
                        |(min, max), [x, y]| {
                            ([min[0].min(x), min[1].min(y)], [max[0].max(x), max[1].max(y)])
                        },
                    );
                    let shown = quad.iter().flat_map(corner).all(f32::is_finite)
                        && min[0] < vp_x1
                        && max[0] > vp_x0
                        && min[1] < vp_y1
                        && max[1] > vp_y0;
                    overhangs |= shown
                        && (min[0] < vp_x0
                            || max[0] > vp_x1
                            || min[1] < vp_y0
                            || max[1] > vp_y1);
                    return shown;
                }
                let (sx, sy) = quad.iter().fold((0.0f32, 0.0f32), |(ax, ay), v| {
                    (ax + v.pos[0] + v.pos_low[0], ay + v.pos[1] + v.pos_low[1])
                });
                let (cx, cy) = (sx / 4.0, sy / 4.0);
                cx.is_finite() && cy.is_finite() && self.holds(cx, cy)
            })
            .flatten()
            .copied()
            .collect::<Vec<_>>()
        };
        (glyphs, overhangs)
    }

    /// Fills (2-D solids, wide and thickened polyline bands, 3-D
    /// faces) project triangle by triangle and are clipped to the
    /// viewport; the clipped convex polygon is re-fanned.
    fn flat_fill(&self, wire: &WireModel) -> Vec<[f32; 3]> {
        let [vp_x0, vp_y0, vp_x1, vp_y1] = self.rect;
        let [back, front] = self.depths;
        let mut projected_fill: Vec<[f32; 3]> = Vec::new();
        for (ti, tri) in wire.fill_tris.as_chunks::<3>().0.iter().enumerate() {
            let corners = [0, 1, 2].map(|k| {
                let low = wire.fill_tris_low.get(ti * 3 + k).copied();
                let low = low.unwrap_or([0.0; 3]);
                let at = std::array::from_fn(|i| f64::from(tri[k][i]) + f64::from(low[i]));
                let at = glam::DVec3::from_array(at);
                (at, self.depth_of(at))
            });
            let flat = |at: glam::DVec3| {
                let [x, y, _] = self.flat_or_gap(at);
                [x, y]
            };
            let clip =
                |ring: &[[f32; 2]]| clip_polygon_to_rect(ring, vp_x0, vp_y0, vp_x1, vp_y1);
            let clipped = if corners.iter().any(|at| self.out_of_depth(at)) {
                let cut = clip_polygon_to_depth(&corners, back, front);
                if cut.len() < 3 {
                    continue;
                }
                clip(&cut.into_iter().map(flat).collect::<Vec<_>>())
            } else {
                let corners = corners.map(|(at, _)| flat(at));
                if corners.iter().flatten().any(|v| !v.is_finite()) {
                    continue;
                }
                clip(&corners)
            };
            for k in 1..clipped.len().saturating_sub(1) {
                for p in [clipped[0], clipped[k], clipped[k + 1]] {
                    projected_fill.push([p[0], p[1], self.z]);
                }
            }
        }
        projected_fill
    }

    /// Whether anything of `line` can reach into the viewport, and whether its
    /// width reaches over an edge.
    fn reach_of(&self, line: &FlatLine) -> (bool, bool) {
        let [vp_x0, vp_y0, vp_x1, vp_y1] = self.rect;
        let FlatLine { points: projected_pts, half_width, .. } = line;
        let half_width = *half_width;
        let reach = half_width.max(1.0);

        // Fast AABB pre-reject.
        let any_near = projected_pts.iter().any(|&[x, y, _]| {
            x.is_finite()
                && y.is_finite()
                && x >= vp_x0 - reach
                && x <= vp_x1 + reach
                && y >= vp_y0 - reach
                && y <= vp_y1 + reach
        });
        let (min_x, max_x, min_y, max_y) =
            projected_pts.iter().filter(|p| p[0].is_finite()).fold(
                (
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                ),
                |(mnx, mxx, mny, mxy), &[x, y, _]| {
                    (mnx.min(x), mxx.max(x), mny.min(y), mxy.max(y))
                },
            );
        let aabb_hits = max_x >= vp_x0 - half_width
            && min_x <= vp_x1 + half_width
            && max_y >= vp_y0 - half_width
            && min_y <= vp_y1 + half_width;
        let overhangs = half_width > 0.0
            && (min_x - half_width < vp_x0
                || max_x + half_width > vp_x1
                || min_y - half_width < vp_y0
                || max_y + half_width > vp_y1);
        (any_near || aabb_hits, overhangs)
    }

    /// Paper-space AABB of the clipped polyline — the cloned model
    /// (UTM) AABB would make click_hit's screen-projected pre-reject
    /// discard the wire (box selection has no pre-reject, which is why
    /// it kept working while picking didn't).
    fn box_of(line: &[[f32; 3]], text: &[TextVertex], fill: &[[f32; 3]]) -> [f32; 4] {
        let mut pmnx = f32::INFINITY;
        let mut pmny = f32::INFINITY;
        let mut pmxx = f32::NEG_INFINITY;
        let mut pmxy = f32::NEG_INFINITY;
        for &[x, y, _] in line.iter().filter(|p| p[0].is_finite()) {
            pmnx = pmnx.min(x);
            pmny = pmny.min(y);
            pmxx = pmxx.max(x);
            pmxy = pmxy.max(y);
        }
        // Glyphs and fills count towards the paper AABB as well — a
        // text-only wire would otherwise stay UNBOUNDED and never pick.
        let glyphs = text
            .iter()
            .map(|v| (v.pos[0] + v.pos_low[0], v.pos[1] + v.pos_low[1]));
        for (x, y) in glyphs.chain(fill.iter().map(|p| (p[0], p[1]))) {
            if x.is_finite() && y.is_finite() {
                pmnx = pmnx.min(x);
                pmny = pmny.min(y);
                pmxx = pmxx.max(x);
                pmxy = pmxy.max(y);
            }
        }
        if pmnx.is_finite() {
            [pmnx, pmny, pmxx, pmxy]
        } else {
            WireModel::UNBOUNDED_AABB
        }
    }

    /// A wide polyline's band width is a geometric width in model
    /// units; the points were just projected into paper units, so
    /// the band (and any per-point taper) must follow the same
    /// scale or the PDF / print exporter strokes a 15-unit bus bar
    /// as 15 mm of paper. Negative values are fixed pixel widths
    /// and zero means "use the lineweight" — both stay as they are.
    fn band_widths(&self, wire: &WireModel, line: &FlatLine) -> Vec<f32> {
        if wire.world_width <= 0.0 {
            return wire.taper_widths.clone();
        }
        if wire.taper_widths.len() != line.points.len() {
            // Without a width per point the band is constant.
            return Vec::new();
        }
        // Cut like the stations, so a cut end has the width the
        // band has there.
        let (_, mut widths) = self.cut_at_edges(line, Some(&wire.taper_widths));
        widths.iter_mut().for_each(|w| *w *= self.scale);
        widths
    }

    /// Searchable runs ride the same projection through the shared
    /// helper, then cull by run-rect overlap — a run straddling the viewport edge is
    /// kept, where origin-only culling would drop visible text.
    fn searchable_runs(&self, wire: &WireModel) -> Vec<crate::scene::model::wire_model::SearchableTextRun> {
        let [vp_x0, vp_y0, vp_x1, vp_y1] = self.rect;
        let mut searchable_text = wire.searchable_text.clone();
        if !searchable_text.is_empty() {
            crate::scene::model::wire_model::map_searchable_runs(
                &mut searchable_text,
                &|p| self.place(p),
            );
            searchable_text.retain(|run| {
                run.origin.iter().all(|v| v.is_finite())
                    && crate::scene::model::wire_model::run_rect_overlap(
                        [run.origin[0], run.origin[1]],
                        run.rotation,
                        run.adv_width as f64,
                        run.height as f64,
                        [vp_x0 as f64, vp_y0 as f64, vp_x1 as f64, vp_y1 as f64],
                    )
            });
        }
        searchable_text
    }

    /// Lay `wire` flat and add what the viewport shows of it to `projected`.
    fn project_wire(&self, wire: &WireModel, projected: &mut Vec<WireModel>) {
        let line = self.flat_line(wire);
        let (mut projected_text, glyph_overhangs) = self.flat_glyphs(wire);
        let projected_fill = self.flat_fill(wire);
        let (reaches, band_overhangs) = self.reach_of(&line);
        let overhangs = glyph_overhangs || band_overhangs;
        // A text-only wire (TEXT / MTEXT carry no stroke `points` since
        // text went SDF-only) has nothing to pre-reject on, so gate both
        // rejections on the glyphs too or it never reaches the sheet.
        if !reaches && projected_text.is_empty() && projected_fill.is_empty() {
            return;
        }

        let (clipped, mut clipped_stations) = self.cut_at_edges(
            &line,
            line.source_length.map(|_| &wire.pattern_stations[..wire.points.len()]),
        );
        if clipped.is_empty() && projected_text.is_empty() && projected_fill.is_empty() {
            return;
        }

        let aabb = Self::box_of(&clipped, &projected_text, &projected_fill);

        // Project snap points + key vertices into the same paper frame,
        // keeping only those inside the viewport rect, so endpoint /
        // midpoint / centre snaps land on the visible sheet geometry
        // instead of the model's UTM coordinates.
        let snap_pts: Vec<(glam::DVec3, model::wire_model::SnapHint)> = wire
            .iter_snap_points()
            .filter_map(|(w, h)| {
                let p = self.flat([w.x, w.y, w.z]);
                (p[0].is_finite() && self.holds(p[0], p[1]))
                    .then(|| (glam::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64), h))
            })
            .collect();
        let key_vertices: Vec<[f64; 3]> = wire
            .key_vertices
            .iter()
            .filter_map(|&[kx, ky, kz]| {
                let p = self.flat([kx, ky, kz]);
                (p[0].is_finite() && self.holds(p[0], p[1]))
                    .then(|| [p[0] as f64, p[1] as f64, p[2] as f64])
            })
            .collect();

        let adapted = view::render::adapt_to_bg(wire.color, self.page_bg);
        // Glyphs carry their own colour: use the same screen-only
        // dimming as wires, preserving source RGBA when plotting.
        for v in &mut projected_text {
            let [tr, tg, tb, ta] = view::render::adapt_to_bg(v.color, self.page_bg);
            v.color = crate::scene::viewport_color::projected_color([tr, tg, tb, ta], self.plot);
        }
        let mut out = wire.clone();
        out.points = clipped.into();
        if out.world_width > 0.0 {
            out.world_width = wire.world_width * self.scale;
        }
        let taper_widths = self.band_widths(wire, &line);
        if out.points.len() != wire.points.len() {
            out.dash_closure = crate::scene::model::wire_model::DashClosure::Open;
        }
        let pattern_stations = if let Some(source_length) = line.source_length {
            for station in &mut clipped_stations {
                *station *= self.scale;
            }
            clipped_stations.push(source_length * self.scale);
            clipped_stations
        } else {
            Vec::new()
        };
        // Paper coordinates are small sheet units — no relative-to-eye
        // residual is needed, and keeping the model wire's points_low
        // here would add a model-scale offset to the paper points.
        out.points_low = Default::default();
        out.point_marker = None;
        out.node_snap_from_dot = false;
        out.key_vertices = key_vertices;
        // Tangent geometry is in model space and can't be trivially
        // re-expressed in paper coords — drop it (no tangent snap on
        // projected viewport content) rather than snap to UTM.
        out.tangent_from_points = false;
        // Same for thickness walls: `points` above were projected and
        // clipped into paper coords, and the clone's wall triangles are
        // still model-space. Left in place they would hit-test at a
        // model-scale offset — a stray catch somewhere out on the sheet.
        // Drop them: an extruded entity inside a floating viewport stays
        // selectable by its edges, which do get projected.
        let prev_extras = wire.geom.extras.as_deref();
        out.geom_mut().extras = crate::scene::model::wire_model::WireExtras {
            snap_pts,
            tangent_geoms: Vec::new(),
            // A text that a face hides in part comes with what shows of it.
            plot_clip: wire
                .plot_clip
                .clone()
                .or_else(|| self.plot_clip.clone())
                .or_else(|| overhangs.then(|| self.border.clone())),
            fill_tris: projected_fill,
            fill_tris_low: Vec::new(),
            pick_tris: Vec::new(),
            pick_tris_low: Vec::new(),
            taper_widths,
            pattern_stations,
            text_verts: projected_text,
            text_by_layer: prev_extras.map_or_else(Vec::new, |e| e.text_by_layer.clone()),
            searchable_text: self.searchable_runs(wire),
            strokes_by_layer: prev_extras.is_some_and(|e| e.strokes_by_layer),
            element_linetype: prev_extras.and_then(|e| e.element_linetype.clone()),
            element_color: prev_extras.and_then(|e| e.element_color),
            solid_normal: prev_extras.and_then(|e| e.solid_normal),
        }
        .into_optional();
        out.aabb = aabb;
        out.color = crate::scene::viewport_color::projected_color(adapted, self.plot);
        out.line_weight_px = wire.line_weight_px;
        out.set_dash_pattern(
            wire.pattern_length() * self.dash_scale,
            wire.pattern().map(|v| v * self.dash_scale),
        );
        let changed = out.points.len() != line.points.len()
            || out.points.iter().zip(&line.points).any(|(a, b)| {
                // Pen-ups are equal; a NaN is not.
                a[0].to_bits() != b[0].to_bits() || a[1].to_bits() != b[1].to_bits()
            });
        if self.plot && changed && out.pattern_length() > 1e-6 && !out.points.is_empty() {
            self.keep_dashes(wire, out, line, projected);
            return;
        }
        projected.push(out);
    }

    /// The pattern was laid out on the whole line: what the viewport shows of
    /// it (`out`) keeps its dashes where they were, a wire for each piece.
    fn keep_dashes(
        &self,
        wire: &WireModel,
        mut out: WireModel,
        line: FlatLine,
        projected: &mut Vec<WireModel>,
    ) {
        let tapers = wire.taper_widths.len() == line.points.len();
        let mut whole = WireModel::solid(String::new(), line.points, wire.color, false);
        if out.world_width > 0.0 && tapers {
            let widths = wire.taper_widths.iter().map(|width| width * self.scale);
            whole.taper_widths = widths.collect();
        }
        whole.set_dash_pattern(out.pattern_length(), out.pattern());
        whole.plinegen = wire.plinegen;
        whole.world_width = out.world_width;
        whole.dash_from_start = wire.dash_from_start;
        if !line.depth_clipped {
            whole.dash_closure = wire.dash_closure;
        }
        if let Some(source_length) = line.source_length {
            whole.pattern_stations = wire.pattern_stations[..wire.points.len()]
                .iter()
                .chain([&source_length])
                .map(|station| station * self.scale)
                .collect();
        }
        let mut pieces = clipped_dash_pieces(&whole, self.rect, self.z).into_iter();
        if let Some(first) = pieces.next() {
            out.points = first.points.into();
            out.pattern_stations = first.stations;
            out.plinegen = true;
            out.dash_closure = Default::default();
            out.taper_widths = first.widths;
        }
        let mut piece = out.clone();
        piece.geom_mut().extras = crate::scene::model::wire_model::WireExtras {
            plot_clip: self.plot_clip.clone(),
            strokes_by_layer: out.strokes_by_layer,
            element_linetype: out.element_linetype.clone(),
            element_color: out.element_color,
            solid_normal: out.solid_normal,
            ..Default::default()
        }
        .into_optional();
        piece.key_vertices = Vec::new();
        projected.push(out);
        for part in pieces {
            let mut piece = piece.clone();
            piece.points = part.points.into();
            piece.pattern_stations = part.stations;
            if !part.widths.is_empty() {
                piece.taper_widths = part.widths;
            }
            projected.push(piece);
        }
    }
}

impl Scene {
    /// The model as each of `viewports` shows it. `tab` is the camera of the Model
    /// tab, which plots as one viewport with no edges and the model at its size.
    pub(super) fn content_wires(
        &self,
        viewports: &[&document::entities::Viewport],
        tab: Option<&view::camera::Camera>,
        plot: bool,
        shade: Option<document::entities::ViewportRenderMode>,
    ) -> Vec<WireModel> {
        let mut result = Vec::new();

        for &vp in viewports {
            let vp_handle = vp.common.handle;

            // ── Fast path: return cached projected wires ──────────────────
            if !plot {
                let cache = self.caches.paper_projected_cache.borrow();
                if let Some((cached_epoch, ref wires)) = cache.get(&vp_handle) {
                    if *cached_epoch == self.epochs.geometry_epoch {
                        result.extend_from_slice(wires);
                        continue;
                    }
                }
            }

            // ── Cache miss: compute projection ────────────────────────────

            // Use camera_for_viewport so the axes match the GPU renderer exactly.
            let cam_frame = match tab.cloned().or_else(|| self.camera_for_viewport(vp_handle)) {
                Some(c) => c,
                None => continue,
            };
            let view = self.sheet_view(vp, &cam_frame, tab.is_some(), plot);
            // The Model tab has no viewport of its own.
            let viewport = tab.is_none().then_some(vp_handle);
            // ── Use cached tessellation (model_wires_for_viewport_arc) ────
            // This eliminates the per-frame tessellate_one() loop that was here
            // previously; tessellation is now O(1) on navigation frames.
            let model_wires = self.wires_in_view(&cam_frame, viewport, plot);
            let mut model_wires = crate::scene::model::instance_model::expand_stubs(&model_wires);
            if plot {
                self.ready_for_plot(vp, &cam_frame, tab.is_some(), &view, shade, model_wires.to_mut());
            }

            let mut projected: Vec<WireModel> = Vec::new();
            for wire in model_wires.iter() {
                view.project_wire(wire, &mut projected);
            }

            // Store in cache, then extend result.
            if !plot {
                self.caches.paper_projected_cache
                    .borrow_mut()
                    .insert(vp_handle, (self.epochs.geometry_epoch, projected.clone()));
            }
            result.extend(projected);
        }

        result
    }

    fn sheet_view(
        &self,
        vp: &document::entities::Viewport,
        cam_frame: &view::camera::Camera,
        on_tab: bool,
        plot: bool,
    ) -> SheetView {
        // Scale (paper units per model unit) comes straight from the camera
        // the GPU uses: the model height shown is `2 * ortho_size`, mapped
        // onto `vp.height` of paper. `camera_for_viewport` already made the
        // saved-view-vs-auto-fit decision (with the twist-correct overlap
        // test), so deriving scale from it keeps the CPU projection (used
        // for hit-test / snap / fit) locked to the GPU render — no second,
        // independently-computed scale that could disagree under a twist.
        let view_height_eff = (cam_frame.ortho_size() * 2.0) as f64;
        let scale = if !on_tab && view_height_eff > 1e-9 {
            (vp.height / view_height_eff) as f32
        } else {
            1.0
        };

        let pcx = vp.center.x as f32;
        let pcy = vp.center.y as f32;
        let pcz = vp.center.z as f32;
        let hw = (vp.width / 2.0) as f32;
        let hh = (vp.height / 2.0) as f32;

        let vp_x0 = pcx - hw;
        let vp_x1 = pcx + hw;
        let vp_y0 = pcy - hh;
        let vp_y1 = pcy + hh;

        let plot_clip = if plot && crate::entities::viewport::is_clipped(vp) {
            let ring = self.clip_boundary_polygon(vp.clip_boundary_handle, pcz);
            (ring.len() >= 3).then(|| {
                ring.into_iter()
                    .map(|[x, y, _]| [x.into(), y.into()])
                    .collect::<std::sync::Arc<[[f64; 2]]>>()
            })
        } else {
            None
        };

        let border: std::sync::Arc<[[f64; 2]]> =
            [[vp_x0, vp_y0], [vp_x1, vp_y0], [vp_x1, vp_y1], [vp_x0, vp_y1]]
                .map(|corner| corner.map(f64::from))
                .into();

        let dash_scale = if self.session.document.header.paper_space_linetype_scaling {
            1.0
        } else {
            scale
        };

        let use_perspective = vp.status.perspective && vp.lens_length > 1.0;
        // How far the camera is from the target plane.
        let eye = use_perspective.then(|| {
            f64::from((vp.view_height as f32 * vp.lens_length as f32 / 24.0).max(0.001))
        });

        // Precompute precision-stable WCS-space projection inputs in
        // f64. The previous f32 inner loop suffered catastrophic
        // cancellation on UTM-scale drawings: `(wire_offset_rel -
        // target_offset_rel).dot(view_right) - view_center` is a
        // small paper offset computed by subtracting two values at
        // ~5e6 magnitude — f32 ULP there is ~0.5 m, so paper output
        // jittered by cm even when the actual model was clean.
        //
        // Do everything WCS-relative in f64; cast to f32 only at the
        // final paper position.
        // Display centre = the camera's target, in WCS. `camera_for_viewport`
        // already folded view_center through the (twisted) view basis and
        // applied the empty-WCS auto-fit, so taking its target keeps the CPU
        // projection identical to the GPU renderer under any twist.
        SheetView {
            rect: [vp_x0, vp_y0, vp_x1, vp_y1],
            z: pcz,
            center: [f64::from(pcx), f64::from(pcy)],
            scale,
            dash_scale,
            target: cam_frame.target,
            right: (cam_frame.rotation * glam::Vec3::X).as_dvec3(),
            up: (cam_frame.rotation * glam::Vec3::Y).as_dvec3(),
            forward: (cam_frame.rotation * glam::Vec3::Z).as_dvec3(),
            view_height: view_height_eff,
            eye,
            depths: depths_in_sight(vp, eye),
            plot,
            page_bg: match on_tab {
                true => self.current_bg(),
                false => self.view_state.paper_bg_color,
            },
            plot_clip,
            border,
        }
    }

    /// Take what its shading hides from the wires `vp` plots, add the lines of
    /// its meshes and make its curves as fine as the sheet shows them.
    fn ready_for_plot(
        &self,
        vp: &document::entities::Viewport,
        cam_frame: &view::camera::Camera,
        on_tab: bool,
        view: &SheetView,
        shade: Option<document::entities::ViewportRenderMode>,
        model_wires: &mut Vec<WireModel>,
    ) {
        // The Model tab has no viewport of its own.
        let viewport = (!on_tab).then_some(vp.common.handle);
        let meshes = self.meshes_in_view(vp, cam_frame, viewport);
        let sight = sight_of(vp, cam_frame, f64::from(view.scale), on_tab);
        let hiding = self.hiding_in(sight, &meshes, model_wires, shade).map(|mut hiding| {
            hiding.window = page_outline(view.plot_clip.as_ref().unwrap_or(&view.border), on_tab);
            hiding.pattern_scale = match on_tab {
                true => self.model_pattern_scale(),
                false => f64::from(view.dash_scale),
            };
            hiding
        });
        let mesh_wires =
            self.mesh_wires_behind(&meshes, model_wires, sight, viewport, shade, hiding.as_ref());
        // Curves are resampled for what this viewport can show: a
        // sagitta of PLOT_SAGITTA_OF_VIEWPORT of its paper size, in
        // model units. Independent of the paper unit (mm or inch).
        // The scale of a plot of the Model tab is not known here.
        let max_sagitta = (!on_tab && view.scale > 0.0)
            .then(|| PLOT_SAGITTA_OF_VIEWPORT * vp.width.max(vp.height) / f64::from(view.scale));
        for wire in model_wires.iter_mut() {
            wire.resample_plot_curve(max_sagitta);
        }
        hollow_solids_seen_aslant(model_wires, cam_frame.rotation * glam::Vec3::Z);
        if let Some(hiding) = &hiding {
            hiding.cut_wires(model_wires, &self.session.document);
        }
        model_wires.extend(mesh_wires);
    }
}
