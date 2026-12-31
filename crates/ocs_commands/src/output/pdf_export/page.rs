//! One page of a PDF: its sheet, its items in drawing order and the pen,
//! layer, clip and tag state they share.

use super::*;
use crate::output::draw_order::{DrawGroup, DrawItem};
use std::sync::Arc;

/// Where a page puts its content and how finely it writes lines.
#[derive(Clone, Copy)]
struct Frame<'a> {
    page: &'a PdfPageInput,
    paper_w: f32,
    paper_h: f32,
    ox: f64,
    oy: f64,
    scale: f32,
    line_step: LineStep,
    dash_window: Option<[f64; 4]>,
}

impl<'a> Frame<'a> {
    fn new(page: &'a PdfPageInput) -> Self {
        Self {
            page,
            paper_w: page.paper_w as f32,
            paper_h: page.paper_h as f32,
            ox: page.offset_x,
            oy: page.offset_y,
            scale: page.scale,
            line_step: LineStep::new(page.options, page.scale),
            dash_window: page.drawn_window(),
        }
    }

    /// The sheet's height in the coordinates of the content.
    fn view_h(&self) -> f64 {
        self.paper_h as f64 / self.scale.max(1e-6) as f64
    }

    fn point(&self, p: glam::DVec2, bezier: bool) -> LinePoint {
        LinePoint {
            p: Point::new(Mm((p.x + self.ox) as f32), Mm((p.y + self.oy) as f32)),
            bezier,
        }
    }

    /// The corners of the plotted part of the drawing, in the coordinates of
    /// the content.
    fn plot_window(&self) -> Option<[[f64; 2]; 4]> {
        let (scale, ox, oy) = (self.scale, self.ox, self.oy);
        (scale.is_finite() && scale > 0.0).then(|| {
            let (w, h) = if matches!(self.page.rotation_deg, 90 | 270) {
                (self.paper_h, self.paper_w)
            } else {
                (self.paper_w, self.paper_h)
            };
            let (x, y, w, h) = self.page.clip.unwrap_or((0.0, 0.0, w / scale, h / scale));
            let (sin, cos) = self.page.content_rotation.sin_cos();
            [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].map(|[x, y]| {
                let (x, y) = (f64::from(x), f64::from(y));
                [cos * x + sin * y - ox, -sin * x + cos * y - oy]
            })
        })
    }

    /// Whether the content is moved, scaled, turned or clipped.
    fn needs_state(&self) -> bool {
        self.page.rotation_deg != 0
            || (self.scale - 1.0).abs() > 1e-6
            || self.page.clip.is_some()
            || self.page.content_rotation != 0.0
    }
}

/// The pen as the content stream last set it; `None` where the next object
/// has to state its own.
#[derive(Default)]
struct Pen {
    color: Option<[f32; 3]>,
    width: Option<f32>,
    cap: Option<LineCapStyle>,
    join: Option<LineJoinStyle>,
    /// Whether lines are known to go out solid. Dashes are cut by hand, so no
    /// other pattern is ever set.
    solid: bool,
}

impl Pen {
    /// After an item that set its own colour, width and dashes.
    fn forget_ink(&mut self) {
        self.color = None;
        self.width = None;
        self.solid = false;
    }

    fn set_width(&mut self, ops: &mut Vec<Op>, width: f32) {
        if self.width.is_none_or(|last| pen_differs(last, width)) {
            ops.push(Op::SetOutlineThickness { pt: Pt(width) });
            self.width = Some(width);
        }
    }

    fn set_solid(&mut self, ops: &mut Vec<Op>) {
        if !self.solid {
            ops.push(Op::SetLineDashPattern {
                dash: LineDashPattern::default(),
            });
            self.solid = true;
        }
    }

    fn set_ends(&mut self, ops: &mut Vec<Op>, cap: LineCapStyle, join: LineJoinStyle) {
        if self.cap != Some(cap) {
            ops.push(Op::SetLineCapStyle { cap });
            self.cap = Some(cap);
        }
        if self.join != Some(join) {
            ops.push(Op::SetLineJoinStyle { join });
            self.join = Some(join);
        }
    }

    fn set_color(&mut self, ops: &mut Vec<Op>, [r, g, b]: [f32; 3]) {
        if self
            .color
            .is_none_or(|c| (c[0] - r).abs() > 0.01 || (c[1] - g).abs() > 0.01 || (c[2] - b).abs() > 0.01)
        {
            let color = Color::Rgb(Rgb {
                r,
                g,
                b,
                icc_profile: None,
            });
            ops.push(Op::SetOutlineColor { col: color.clone() });
            ops.push(Op::SetFillColor { col: color });
            self.color = Some([r, g, b]);
        }
    }
}

/// What the items of a group drawn one after the other share.
struct Runs<'a> {
    pen: Pen,
    /// Consecutive items on one drawing layer share a marked-content run,
    /// so a viewer's layer panel can hide that layer.
    layer: Option<&'a str>,
    /// The viewport clip in force: consecutive objects of one viewport
    /// share one `q clip W* n … Q` instead of each restating the clip.
    clip: Option<Arc<[[f64; 2]]>>,
    /// Transparency and viewport clips share an item-local graphics state
    /// inside the marked-content layer run.
    alpha_states: std::collections::HashMap<u8, ExtendedGraphicsStateId>,
    state_open: bool,
    /// An item of a block reference with object data is its own
    /// marked-content sequence, inside the layer run and the viewport
    /// clip, so a viewer finds the reference's properties under it.
    tag_open: bool,
}

impl<'a> Runs<'a> {
    fn new() -> Self {
        Self {
            pen: Pen {
                cap: Some(LineCapStyle::Round),
                join: Some(LineJoinStyle::Round),
                ..Pen::default()
            },
            layer: None,
            clip: None,
            alpha_states: std::collections::HashMap::new(),
            state_open: false,
            tag_open: false,
        }
    }

    /// End what the last item opened and open what `item` needs.
    fn begin_item(
        &mut self,
        ops: &mut Vec<Op>,
        doc: &mut PdfDocument,
        layer_ids: &mut std::collections::HashMap<String, printpdf::LayerInternalId>,
        tagged: &mut Vec<usize>,
        frame: &Frame<'a>,
        item: DrawItem<'a>,
    ) {
        if self.state_open {
            ops.push(Op::RestoreGraphicsState);
            self.state_open = false;
            // Q restores whatever was set before the q, not the page
            // default: force the next object to state its own.
            self.pen = Pen::default();
        }
        if self.tag_open {
            ops.push(Op::EndMarkedContent);
            self.tag_open = false;
        }
        let options = frame.page.options;
        // A flat PDF (no layer information) has no layer runs at all.
        let layer = options.pdf_layers.then(|| item.layer(&frame.page.content)).flatten();
        let viewport_clip = item.wire().and_then(|wire| wire.plot_clip.clone());
        let same_clip = match (&viewport_clip, &self.clip) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a[..] == b[..],
            (None, None) => true,
            _ => false,
        };
        if self.clip.is_some() && (!same_clip || layer != self.layer) {
            ops.push(Op::RestoreGraphicsState);
            self.clip = None;
            self.pen = Pen::default();
        }
        self.set_layer(ops, doc, layer_ids, layer);
        if let (Some(ring), None) = (viewport_clip, &self.clip) {
            ops.push(Op::SaveGraphicsState);
            let points = ring
                .iter()
                .map(|&[x, y]| {
                    [
                        ((x + frame.ox) * f64::from(MM_TO_PT)) as f32,
                        ((y + frame.oy) * f64::from(MM_TO_PT)) as f32,
                    ]
                })
                .collect();
            clip_path(ops, vec![points]);
            self.clip = Some(ring);
        }
        let handle = match item {
            DrawItem::WireFill(wire) | DrawItem::Wire(wire) | DrawItem::Text(wire) => {
                crate::scene::Scene::handle_from_wire_name(&wire.name)
            }
            DrawItem::Hatch(hatch) => hatch.entity,
            DrawItem::Image(_) => None,
        };
        if let Some(&object) = handle.and_then(|handle| frame.page.content.object_of.get(&handle)) {
            let mcid = printpdf::DictItem::Int(tagged.len() as i64);
            ops.push(Op::BeginMarkedContentWithProperties {
                tag: "Figure".into(),
                properties: printpdf::DictItem::Dict {
                    map: std::collections::BTreeMap::from([("MCID".to_string(), mcid)]),
                },
            });
            tagged.push(object);
            self.tag_open = true;
        }
        let alpha = match item {
            DrawItem::WireFill(w) | DrawItem::Wire(w) | DrawItem::Text(w) => Some(w.color[3]),
            // Wipeouts mask with paper white and stay opaque.
            DrawItem::Hatch(h) if h.name != "WIPEOUT_FILL" => Some(h.color[3]),
            _ => None,
        };
        if let Some(alpha) = object_alpha(alpha, options) {
            ops.push(Op::SaveGraphicsState);
            self.state_open = true;
            let gs = self
                .alpha_states
                .entry(alpha)
                .or_insert_with(|| {
                    let a = alpha as f32 / 255.0;
                    // printpdf 0.9.1 swaps the serialized CA/ca keys; set both.
                    doc.add_graphics_state(
                        ExtendedGraphicsState::default()
                            .with_current_fill_alpha(a)
                            .with_current_stroke_alpha(a),
                    )
                })
                .clone();
            ops.push(Op::LoadGraphicsState { gs });
        }
    }

    fn set_layer(
        &mut self,
        ops: &mut Vec<Op>,
        doc: &mut PdfDocument,
        layer_ids: &mut std::collections::HashMap<String, printpdf::LayerInternalId>,
        layer: Option<&'a str>,
    ) {
        if layer == self.layer {
            return;
        }
        if self.layer.is_some() {
            ops.push(Op::EndLayer);
        }
        if let Some(name) = layer {
            let layer_id = layer_ids
                .entry(name.to_string())
                .or_insert_with(|| {
                    let mut layer = printpdf::Layer::new(name);
                    layer.creator = "Open CAD Studio".into();
                    doc.add_layer(&layer)
                })
                .clone();
            ops.push(Op::BeginLayer { layer_id });
        }
        self.layer = layer;
    }

    fn finish(self, ops: &mut Vec<Op>) {
        if self.state_open {
            ops.push(Op::RestoreGraphicsState);
        }
        if self.tag_open {
            ops.push(Op::EndMarkedContent);
        }
        if self.clip.is_some() {
            ops.push(Op::RestoreGraphicsState);
        }
        if self.layer.is_some() {
            ops.push(Op::EndLayer);
        }
    }
}

/// The page's rotation, scale and clip, and the turn of its content. PDF uses
/// an mm-based coordinate system with its origin at the bottom left; the state
/// is saved first and restored after drawing.
fn push_page_transform(ops: &mut Vec<Op>, frame: &Frame) {
    let (cos_a, sin_a, tx, ty) = match frame.page.rotation_deg {
        // `paper_w`/`paper_h` are already the effective, rotation-swapped
        // page dimensions. A 90° turn maps x' = page_w - y, y' = x;
        // 270° maps x' = y, y' = page_h - x.
        90 => (0.0_f64, 1.0_f64, frame.paper_w as f64, 0.0),
        180 => (
            -1.0_f64,
            0.0_f64,
            frame.paper_w as f64,
            frame.paper_h as f64,
        ),
        270 => (0.0_f64, -1.0_f64, 0.0, frame.paper_h as f64),
        _ => (1.0_f64, 0.0_f64, 0.0, 0.0),
    };
    let s = frame.scale as f64;
    // PDF CTM: [a b c d e f] = [cos*s sin*s -sin*s cos*s tx ty]
    ops.push(Op::SaveGraphicsState);
    // Convert mm translation to points (1 mm = 2.834645 pt).
    let tx_pt = (tx * 2.834645) as f32;
    let ty_pt = (ty * 2.834645) as f32;
    ops.push(Op::SetTransformationMatrix {
        matrix: printpdf::CurTransMat::Raw([
            (cos_a * s) as f32,
            (sin_a * s) as f32,
            (-(sin_a) * s) as f32,
            (cos_a * s) as f32,
            tx_pt,
            ty_pt,
        ]),
    });
    // Clip rectangle (mm), applied in the pre-scale coordinate space so it
    // matches the wires drawn under the same CTM.
    if let Some((cx, cy, cw, ch)) = frame.page.clip {
        ops.push(Op::DrawPolygon {
            polygon: Polygon {
                rings: vec![PolygonRing {
                    points: vec![
                        LinePoint {
                            p: Point {
                                x: Pt(cx * MM_TO_PT),
                                y: Pt(cy * MM_TO_PT),
                            },
                            bezier: false,
                        },
                        LinePoint {
                            p: Point {
                                x: Pt((cx + cw) * MM_TO_PT),
                                y: Pt(cy * MM_TO_PT),
                            },
                            bezier: false,
                        },
                        LinePoint {
                            p: Point {
                                x: Pt((cx + cw) * MM_TO_PT),
                                y: Pt((cy + ch) * MM_TO_PT),
                            },
                            bezier: false,
                        },
                        LinePoint {
                            p: Point {
                                x: Pt(cx * MM_TO_PT),
                                y: Pt((cy + ch) * MM_TO_PT),
                            },
                            bezier: false,
                        },
                    ],
                }],
                mode: PaintMode::Clip,
                winding_order: WindingOrder::NonZero,
            },
        });
    }
    // The clip is in the turned space, so the turn follows it.
    let turn = frame.page.content_rotation;
    if turn != 0.0 {
        let (sin, cos) = turn.sin_cos();
        ops.push(Op::SetTransformationMatrix {
            matrix: printpdf::CurTransMat::Raw([
                cos as f32,
                sin as f32,
                -sin as f32,
                cos as f32,
                0.0,
                0.0,
            ]),
        });
    }
}

/// Drop the items whose ink misses the export window. They would only be
/// clipped away, yet still written: a window over a corner of a large drawing
/// came out as a blank page of several megabytes. Without a window the sheet
/// itself is the window: an extents plot wrote everything beyond the page edge
/// too, 7 MB a page (#3382).
fn retain_visible(items: &mut Vec<DrawItem>, frame: &Frame) {
    let page = frame.page;
    let s = f64::from(frame.scale.max(1e-6));
    let window = match page.clip {
        Some((cx, cy, cw, ch)) => [cx as f64, cy as f64, (cx + cw) as f64, (cy + ch) as f64],
        None => {
            let (tx, ty) = match page.rotation_deg {
                90 => (frame.paper_w as f64, 0.0),
                180 => (frame.paper_w as f64, frame.paper_h as f64),
                270 => (0.0, frame.paper_h as f64),
                _ => (0.0, 0.0),
            };
            crate::output::plot::turned_bounds(
                -f64::from(page.rotation_deg).to_radians(),
                [
                    -tx / s,
                    -ty / s,
                    (frame.paper_w as f64 - tx) / s,
                    (frame.paper_h as f64 - ty) / s,
                ],
            )
        }
    };
    let marker_h = frame.paper_h as f64 / s;
    let window = crate::output::plot::turned_bounds(-page.content_rotation, window);
    items.retain(|item| {
        let bounds = match item {
            DrawItem::WireFill(wire) | DrawItem::Wire(wire) | DrawItem::Text(wire) => {
                wire_sheet_bounds(&wire.wire, frame.ox, frame.oy, marker_h)
            }
            DrawItem::Hatch(hatch) => hatch_sheet_bounds(hatch, frame.ox, frame.oy),
            DrawItem::Image(_) => None,
        };
        bounds.is_none_or(|b| sheet_overlaps(b, window))
    });
}

/// How a wire's lines are drawn on the white sheet.
struct WireLook {
    color: [f32; 3],
    /// The plot style's pen in points, where it gives one.
    lineweight: Option<f32>,
    cap: LineCapStyle,
    join: LineJoinStyle,
}

impl WireLook {
    fn of(wire: &WireModel, plot_style: Option<&PlotStyleTable>, options: PdfPlotOptions) -> Self {
        let [mut r, mut g, mut b, a] = wire.color;
        // CTB uses the ACI row. STB applies the selected style to any object color.
        let mut lw_override: Option<f32> = None;
        let mut screening = 1.0;
        let mut color_overridden = false;
        let mut cap = None;
        let mut join = None;
        if let Some(ctb) = plot_style {
            if wire.aci > 0 || ctb.is_stb {
                if let Some([cr, cg, cb]) = ctb.resolve_style_color(wire.aci) {
                    r = cr;
                    g = cg;
                    b = cb;
                    color_overridden = true;
                }
                lw_override = ctb
                    .resolve_style_lineweight(wire.aci)
                    .map(|mm| pen_pt(mm * MM_TO_PT));
                screening = ctb.resolve_style_screening(wire.aci);
                if let Some(entry) = ctb.aci_entries.get(wire.aci as usize) {
                    cap = match entry.end_style {
                        0 => Some(LineCapStyle::Butt),
                        1 | 3 => Some(LineCapStyle::ProjectingSquare),
                        2 => Some(LineCapStyle::Round),
                        _ => None,
                    };
                    join = match entry.join_style {
                        0 => Some(LineJoinStyle::Miter),
                        1 | 3 => Some(LineJoinStyle::Bevel),
                        2 => Some(LineJoinStyle::Round),
                        _ => None,
                    };
                }
            }
        }
        // Colour 7 plots black on the white sheet (only when no CTB
        // override was applied).
        // `aci == 0` is an explicit true colour and plots as drawn, like the
        // hatch pass (#1621).
        if !color_overridden {
            [r, g, b] = object_to_paper(wire.aci, [r, g, b]);
        }
        // A wide polyline's band is geometry: square ends at its vertices
        // and mitred corners, whatever pen the plot style gives lines.
        let (cap, join) = if wire.world_width > 0.0 {
            (Some(LineCapStyle::Butt), Some(LineJoinStyle::Miter))
        } else {
            (cap, join)
        };
        Self {
            color: plotted_color([r, g, b], a, screening, options),
            lineweight: lw_override,
            cap: cap.unwrap_or(LineCapStyle::Round),
            join: join.unwrap_or(LineJoinStyle::Round),
        }
    }

    /// The pen of the object's lines on paper, in points.
    fn physical_pen(&self, wire: &WireModel, options: PdfPlotOptions) -> f32 {
        if options.object_lineweights {
            self.lineweight
                .unwrap_or_else(|| pen_pt(wire.line_weight_px * LW_PX_TO_PT))
        } else {
            0.0
        }
    }
}

/// A dashed wire cut into its dashes, as the screen lays them out: a dash
/// array can neither align a run's ends nor fit a closed path, and its
/// whole-point entries round away a pattern only a fraction of a drawing unit
/// long (an inch sheet, #1739).
fn emit_dashes(ops: &mut Vec<Op>, wire: &WireModel, dot: f32, frame: &Frame) {
    let dashes = crate::scene::pipeline::wire_gpu::wire_distances(wire);
    let mut stroke: Vec<LinePoint> = Vec::new();
    for index in 0..wire.points.len().saturating_sub(1) {
        if !wire.points[index][0].is_finite() || !wire.points[index + 1][0].is_finite()
        {
            flush_line(ops, &stroke, None, frame.line_step);
            stroke.clear();
            continue;
        }
        let start = wire.point_world(index, frame.view_h());
        let end = wire.point_world(index + 1, frame.view_h());
        let point = |t: f64| LinePoint {
            p: Point::new(
                Mm((start.x + (end.x - start.x) * t + frame.ox) as f32),
                Mm((start.y + (end.y - start.y) * t + frame.oy) as f32),
            ),
            bezier: false,
        };
        let ranges = crate::output::plot::segment_dashes(
            wire,
            &dashes,
            index,
            [start.truncate(), end.truncate()],
            dot,
            frame.dash_window,
        );
        if ranges.is_empty() {
            flush_line(ops, &stroke, None, frame.line_step);
            stroke.clear();
        }
        for [from, to] in ranges {
            // A dash running on across a vertex stays one stroke.
            if from > 0.0 || stroke.is_empty() {
                flush_line(ops, &stroke, None, frame.line_step);
                stroke.clear();
                stroke.push(point(from));
            }
            stroke.push(point(to));
            if to < 1.0 {
                flush_line(ops, &stroke, None, frame.line_step);
                stroke.clear();
            }
        }
    }
    flush_line(ops, &stroke, None, frame.line_step);
}

/// A circle or arc as its curve, not as chords.
fn emit_curve(ops: &mut Vec<Op>, spans: Vec<[glam::DVec2; 4]>, frame: &Frame) {
    // A polyline's pieces each start a line of their own.
    let mut curve = vec![frame.point(spans[0][0], false)];
    let mut last = spans[0][0];
    for [start, c1, c2, end] in spans {
        if start != last {
            flush_line(ops, &curve, None, frame.line_step);
            curve = vec![frame.point(start, false)];
        }
        curve.extend([frame.point(c1, true), frame.point(c2, true), frame.point(end, false)]);
        last = end;
    }
    flush_line(ops, &curve, None, frame.line_step);
}

/// A tapered band. Its width varies along each segment, which one stroke width
/// cannot draw: each segment fills its own quad, and a segment without width
/// is a plain line at the pen weight.
fn emit_tapered(
    ops: &mut Vec<Op>,
    wire: &WireModel,
    pen: &mut Pen,
    thin: f32,
    pen_divisor: f32,
    frame: &Frame,
) {
    // The band's quads meet at its vertices: one path for all.
    let mut quads: Vec<[[f32; 2]; 4]> = Vec::new();
    let dot = linetype_dot_mm(true, thin * pen_divisor / MM_TO_PT);
    for piece in
        crate::output::plot::taper_pieces(wire, frame.view_h(), frame.scale, dot, frame.dash_window)
    {
        match piece {
            crate::output::plot::TaperPiece::Line(a, b) => {
                pen.set_width(ops, thin);
                flush_line(ops, &[frame.point(a, false), frame.point(b, false)], None, frame.line_step);
            }
            crate::output::plot::TaperPiece::Quad(quad) => {
                quads.push(quad.map(|p| [(p.x + frame.ox) as f32, (p.y + frame.oy) as f32]));
            }
        }
    }
    emit_merged_fill(ops, quads.iter().map(|quad| &quad[..]));
}

/// A wide polyline's band. Its segments arrive pen-up separated; the ones that
/// meet go out as one path, closed when it comes back to its start, so each
/// corner gets the mitre join instead of two overlapping ends.
fn emit_band(ops: &mut Vec<Op>, wire: &WireModel, frame: &Frame) {
    for path in crate::output::plot::band_paths(wire, frame.view_h()) {
        let mut points = vec![frame.point(path.start, false)];
        for (controls, end) in path.steps {
            points.extend(controls.into_iter().flatten().map(|c| frame.point(c, true)));
            points.push(frame.point(end, false));
        }
        flush_stroke(ops, &points, None, frame.line_step, false, path.closed);
    }
}

/// A thin line. With `chain` the pieces that meet stay in one path, where
/// round caps and joins draw a corner of two strokes exactly as one path draws
/// it: a frame of four edges is one path then (or one `re`) instead of four
/// strokes, a third of the bytes.
///
/// NaN = pen-up. Points are the "high" half of a double-single pair; the
/// `points_low` residual is folded in and the offset cancelled in f64 before
/// narrowing. Dropping the residual (or narrowing first) snaps a UTM drawing
/// onto the f32 grid — ~3 cm across, ~50 cm along northing — which is exactly
/// the distortion the plot showed while low-coordinate drawings came out clean.
/// The result is a sheet-mm value in single digits, so f32 is lossless from
/// here.
fn emit_thin_line(
    ops: &mut Vec<Op>,
    wire: &WireModel,
    dot_radius: Option<Pt>,
    chain: bool,
    frame: &Frame,
) {
    let mut segment: Vec<LinePoint> = Vec::new();
    let mut pen_up = false;
    for (pi, &[x, y, _z]) in wire.points.iter().enumerate() {
        if x.is_nan() || y.is_nan() {
            if chain {
                pen_up = true;
            } else {
                flush_line(ops, &segment, dot_radius, frame.line_step);
                segment.clear();
            }
        } else {
            let point = wire.point_world(pi, frame.view_h());
            let p = Point::new(Mm((point.x + frame.ox) as f32), Mm((point.y + frame.oy) as f32));
            if pen_up {
                pen_up = false;
                let joined = segment.last().is_some_and(|last| {
                    (last.p.x.0 - p.x.0).abs() <= 1e-4 && (last.p.y.0 - p.y.0).abs() <= 1e-4
                });
                if joined {
                    continue;
                }
                flush_stroke(ops, &segment, dot_radius, frame.line_step, chain, false);
                segment.clear();
            }
            segment.push(LinePoint { p, bezier: false });
        }
    }
    flush_stroke(ops, &segment, dot_radius, frame.line_step, chain, false);
}

fn emit_wire(
    ops: &mut Vec<Op>,
    pen: &mut Pen,
    wire: &WireModel,
    plot_style: Option<&PlotStyleTable>,
    frame: &Frame,
) {
    let (options, scale) = (frame.page.options, frame.scale);
    if wire.color[3] < 0.01 {
        return;
    }
    // Skip screen-only paper helpers. The PDF page supplies its own white
    // boundary, and the printable-area rectangle is a UI guide, not ink.
    if matches!(
        wire.name.as_str(),
        "__paper_boundary__" | "paper_printable_area"
    ) {
        return;
    }
    let look = WireLook::of(wire, plot_style, options);
    pen.set_ends(ops, look.cap, look.join);
    pen.set_color(ops, look.color);

    // Line weight: style override or object weight. Normal output divides
    // by the page transform so physical pen widths stay constant; the
    // scale-lineweights option deliberately keeps the transformed width.
    //
    // A wide polyline is the exception: its band is a geometric width in
    // drawing units, so it must SCALE with the plot (no `/ scale`). Stroke
    // the centre-line at `world_width`, converted mm → pt exactly like the
    // geometry coordinates so the CTM scale renders the band at its true
    // size; the linetype dash pattern below then strokes it dashed. This
    // replaces the model-space hatch band that the shader-band change
    // dropped, and overrides any CTB pen weight (the width is geometry, not
    // a lineweight).
    let pen_divisor = if options.scale_lineweights {
        1.0
    } else {
        scale.max(1e-6)
    };
    let thin = look.physical_pen(wire, options) / pen_divisor;
    let width = if wire.world_width > 0.0 {
        wire.world_width * MM_TO_PT
    } else {
        thin
    };
    pen.set_width(ops, width);

    // Linetype dash pattern. Without this every wire exported as a solid
    // line regardless of its linetype (dashed / centre / dash-dot). (#155)
    // A pattern shorter on paper than a pen can resolve plots as a
    // solid line: cutting it into dashes wrote millions of invisible
    // pieces, a 70 MB page for a layout of inch-scale sheets (#3334).
    let pattern_len = wire.pattern_length();
    // The pieces of a tapered band are cut into its dashes below.
    let tapered = wire.world_width > 0.0 && !wire.taper_widths.is_empty();
    let dashed = !tapered
        && pattern_len > 1e-6
        && pattern_len * scale >= MIN_PLOT_PATTERN_MM
        && wire.pattern().iter().any(|&run| run != 0.0);
    pen.set_solid(ops);
    if dashed {
        let pen = look
            .lineweight
            .filter(|_| options.object_lineweights)
            .unwrap_or(wire.line_weight_px * LW_PX_TO_PT);
        let dot =
            linetype_dot_mm(look.cap == LineCapStyle::Butt, pen / MM_TO_PT) / scale.max(1e-6);
        emit_dashes(ops, wire, dot, frame);
    } else if let Some(spans) = crate::output::plot::wire_arc_beziers(wire, frame.view_h()) {
        emit_curve(ops, spans, frame);
    } else if tapered {
        emit_tapered(ops, wire, pen, thin, pen_divisor, frame);
    } else if wire.world_width > 0.0 {
        emit_band(ops, wire, frame);
    } else {
        let dot_radius = (wire.name == "viewport_hatch_pattern")
            .then_some(Pt(SCREEN_DOT_MM * MM_TO_PT / (2.0 * scale.max(1e-6))));
        let chain = dot_radius.is_none()
            && look.cap == LineCapStyle::Round
            && look.join == LineJoinStyle::Round;
        emit_thin_line(ops, wire, dot_radius, chain, frame);
    }
}

/// The white sheet and the state the whole page draws under. With merged lines
/// the page multiplies; the state that blends normally again is returned.
fn begin_sheet(
    ops: &mut Vec<Op>,
    doc: &mut PdfDocument,
    frame: &Frame,
) -> Option<ExtendedGraphicsStateId> {
    // White page background.
    ops.push(Op::SetFillColor {
        col: Color::Rgb(Rgb {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            icc_profile: None,
        }),
    });
    ops.push(Op::DrawRectangle {
        rectangle: printpdf::Rect::from_wh(Mm(frame.paper_w).into(), Mm(frame.paper_h).into()),
    });

    let normal_blend = if frame.page.options.merge_lines {
        let merge = doc.add_graphics_state(
            ExtendedGraphicsState::default().with_blend_mode(BlendMode::multiply()),
        );
        let normal = doc.add_graphics_state(
            ExtendedGraphicsState::default().with_blend_mode(BlendMode::normal()),
        );
        ops.push(Op::SaveGraphicsState);
        ops.push(Op::LoadGraphicsState { gs: merge });
        Some(normal)
    } else {
        None
    };

    // Round line caps/joins for CAD aesthetics.
    ops.push(Op::SetLineCapStyle {
        cap: LineCapStyle::Round,
    });
    ops.push(Op::SetLineJoinStyle {
        join: LineJoinStyle::Round,
    });
    normal_blend
}

/// What the pages of a document share.
pub(super) struct Shared {
    pub(super) images: ImageResources,
    pub(super) text_fonts: TextFonts,
    /// One optional-content group per drawing layer.
    pub(super) layer_ids: std::collections::HashMap<String, printpdf::LayerInternalId>,
    pub(super) shadings: GradientShadings,
    pub(super) underlays: UnderlayForms,
    /// The faces of the searchable text layer.
    pub(super) fonts: SearchableFontSet,
}

pub(super) fn append_pdf_page(
    doc: &mut PdfDocument,
    shared: &mut Shared,
    page: &PdfPageInput,
    fallback_plot_style: Option<&PlotStyleTable>,
) -> Result<Vec<usize>, String> {
    // Paper dimensions are validated like the content coordinates below: a
    // NaN/inf/zero sheet (`width < MIN` compares false for NaN) would be
    // serialized verbatim into a MediaBox no conforming viewer can display,
    // and printpdf's own parser would still accept it.
    if !page.paper_w.is_finite()
        || !page.paper_h.is_finite()
        || page.paper_w <= 0.0
        || page.paper_h <= 0.0
    {
        return Err("plot sheet size is not valid".into());
    }
    // The object each marked-content id of this page tags (`/MCID` = index).
    let mut tagged: Vec<usize> = Vec::new();
    let frame = Frame::new(page);
    let plot_window = frame.plot_window();
    let options = page.options;
    let mut ops: Vec<Op> = Vec::new();
    let mut plot_styles = ObjectPlotStyles::new(page.plot_style.as_ref().or(fallback_plot_style));

    let normal_blend = begin_sheet(&mut ops, doc, &frame);
    let needs_state = frame.needs_state();
    if needs_state {
        push_page_transform(&mut ops, &frame);
    }
    for group in DrawGroup::of(&page.content) {
        let joined = group.joined_wires();
        let mut items = group.items(&joined, true);
        retain_visible(&mut items, &frame);
        let mut runs = Runs::new();
        for item in items {
            runs.begin_item(&mut ops, doc, &mut shared.layer_ids, &mut tagged, &frame, item);
            let plot_style = item.plot_style(&page.content, &mut plot_styles);
            let sheet = Sheet {
                ox: frame.ox,
                oy: frame.oy,
                scale: frame.scale,
                plot_style,
                options,
                normal_blend: normal_blend.as_ref(),
            };
            match item {
                DrawItem::WireFill(wire) => {
                    emit_wire_fills(
                        &mut ops,
                        &mut shared.shadings,
                        std::slice::from_ref(&wire.wire),
                        wire.draw_depth,
                        sheet,
                    );
                    runs.pen.forget_ink();
                }
                DrawItem::Hatch(hatch) => {
                    emit_hatch(&mut ops, &mut shared.shadings, hatch, sheet);
                    runs.pen.forget_ink();
                }
                DrawItem::Text(wire) => {
                    // Outlined runs (stroke fonts, shaped/mixed scripts) keep
                    // their vector outlines and add an *invisible* (`Tr 3`) text
                    // layer on top for searching, copying and screen readers.
                    // A run that went out as embedded-font text is already
                    // searchable; only outlined runs need the invisible layer.
                    let embedded = emit_text(
                        &mut ops,
                        &mut shared.text_fonts,
                        std::slice::from_ref(&wire.wire),
                        sheet,
                    );
                    if !embedded {
                        emit_searchable_text(
                            &mut ops,
                            std::slice::from_ref(&wire.wire),
                            sheet,
                            page.clip,
                            &shared.fonts,
                        );
                    }
                    runs.pen.forget_ink();
                }
                DrawItem::Image(image) => {
                    emit_image(
                        doc,
                        &mut shared.images,
                        &mut shared.underlays,
                        &mut ops,
                        image,
                        sheet,
                        plot_window,
                    )?;
                }
                DrawItem::Wire(wire) => {
                    emit_wire(&mut ops, &mut runs.pen, &wire.wire, plot_style, &frame);
                }
            }
        }
        runs.finish(&mut ops);
    }

    if needs_state {
        ops.push(Op::RestoreGraphicsState);
    }
    if options.merge_lines {
        ops.push(Op::RestoreGraphicsState);
    }
    if let Some(stamp) = page.plot_stamp() {
        emit_plot_stamp(&mut ops, &stamp, &mut shared.text_fonts, options);
    }

    let page = PdfPage::new(Mm(frame.paper_w), Mm(frame.paper_h), ops);
    doc.pages.push(page);
    Ok(tagged)
}
