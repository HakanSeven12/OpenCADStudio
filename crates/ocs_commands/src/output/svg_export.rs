// SVG export — vector plot from the shared paper-space `PlotPage` model.
//
// Each page becomes one standalone `.svg` file in millimetre user units
// (`viewBox="0 0 paper_w paper_h"`), Y-flipped because SVG's origin is
// top-left while the plot geometry (like PDF) is bottom-left. Rotation and
// plot scale are baked into the coordinates with the same transform the PDF
// backend puts in its page CTM, so the two outputs agree geometrically.
//
// Scope notes (prototype):
// - Text defaults to searchable `<text>` runs (the same `SearchableTextRun`
//   source as the PDF search layer). `text_as_outlines` instead re-emits the
//   positioned SDF quads as font-independent vector strokes and fills.
// - Dashes are cut like the PDF and DWF ones, each a path of its own; non-affine
//   (perspective) image quads are drawn with their affine corner fit.
// - Like PDF export this is native-only for file writing; `build_svg` itself
//   is pure and works on wasm too.

use std::path::Path;

use crate::output::pdf_export::{index_to_paper, linetype_dot_mm, object_to_paper};
use crate::output::plot_stamp::PlotStamp;
use crate::output::draw_order::{DrawGroup, DrawItem};
use crate::output::plot::{self, GradientRun, PlotImage, PlotOptions, PlotPage};
use crate::io::plot_style::{ObjectPlotStyles, PlotStyleTable, PlotStyleTableExt};
use crate::scene::WireModel;
use crate::scene::model::hatch_model::{GradientContours, HatchModel, HatchPattern};

/// Screen pixels (96 dpi) to millimetres.
const PX_TO_MM: f64 = 25.4 / 96.0;

/// `vector-effect="non-scaling-stroke"` when the opt-in SVG option is on. It
/// affects only stroked paths; the CAD plot scale and PDF output never change.
fn non_scaling_stroke_attr(options: PlotOptions) -> &'static str {
    if options.non_scaling_stroke {
        " vector-effect=\"non-scaling-stroke\""
    } else {
        ""
    }
}

/// PDF points to millimetres (for CTB lineweights, which resolve in mm already
/// here — kept for the hairline floor only).
const PT_TO_MM: f64 = 25.4 / 72.0;
/// Helvetica cap-height fraction of em, same value the PDF backend uses to
/// size its fallback font from a run's cap height.
pub(crate) const HELVETICA_CAP_RATIO: f64 = 0.72;

// ── Public entry points ────────────────────────────────────────────────────

/// Export one page to an SVG file.
#[cfg(not(target_arch = "wasm32"))]
pub fn export_svg(page: &PlotPage, path: &Path) -> Result<(), String> {
    export_svg_pages(std::slice::from_ref(page), path, None)
}

/// Export several pages. One page writes `path` itself; several write
/// `<stem>-1.svg`, `<stem>-2.svg`, … beside `path` (SVG has no multi-page
/// container, unlike PDF).
#[cfg(not(target_arch = "wasm32"))]
pub fn export_svg_pages(
    pages: &[PlotPage],
    path: &Path,
    plot_style: Option<&PlotStyleTable>,
) -> Result<(), String> {
    if pages.is_empty() {
        return Err("No pages were selected.".into());
    }
    if pages.len() == 1 {
        let svg = build_svg(&pages[0], plot_style)?;
        return write_svg_atomically(path, svg.as_bytes());
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "drawing".to_string());
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    for (index, page) in pages.iter().enumerate() {
        let svg = build_svg(page, plot_style).map_err(|e| format!("Page {}: {e}", index + 1))?;
        let numbered = parent.join(format!("{stem}-{}.svg", index + 1));
        write_svg_atomically(&numbered, svg.as_bytes())
            .map_err(|e| format!("Page {}: {e}", index + 1))?;
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub fn export_svg(_page: &PlotPage, _path: &Path) -> Result<(), String> {
    Err("SVG export is not available in the web version.".into())
}

#[cfg(target_arch = "wasm32")]
pub fn export_svg_pages(
    _pages: &[PlotPage],
    _path: &Path,
    _plot_style: Option<&PlotStyleTable>,
) -> Result<(), String> {
    Err("SVG export is not available in the web version.".into())
}

/// Write beside the destination, then rename atomically (same pattern as the
/// PDF and DWG savers: a failed write never truncates the previous file).
#[cfg(not(target_arch = "wasm32"))]
fn write_svg_atomically(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp_path = crate::io::save_temp_path(path);
    if let Err(error) = std::fs::write(&temp_path, bytes) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(format!("Failed to write SVG data: {error}"));
    }
    if let Err(error) = crate::io::replace_save_file(&temp_path, path, false) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(format!("Failed to replace SVG file: {error}"));
    }
    crate::io::remove_stale_save_temps(path);
    Ok(())
}

/// The plot window on the page as x, y, width and height, in the same
/// pre-transform space as the PDF clip path.
fn plot_clip_rect((cx, cy, cw, ch): (f32, f32, f32, f32), map: &PageMap) -> Option<[f64; 4]> {
    // Map the corners and take the bounds (rotation keeps axis-alignment
    // for 0/90/180/270).
    let corners = [
        map.apply(cx as f64, cy as f64),
        map.apply((cx + cw) as f64, cy as f64),
        map.apply((cx + cw) as f64, (cy + ch) as f64),
        map.apply(cx as f64, (cy + ch) as f64),
    ];
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for (x, y) in corners {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    (x1 > x0
        && y1 > y0
        && x0.is_finite()
        && y0.is_finite()
        && x1.is_finite()
        && y1.is_finite())
        .then_some([x0, y0, x1 - x0, y1 - y0])
}

/// The SVG matrix that turns the content by `angle` (radians).
fn content_turn(map: &PageMap, angle: f64) -> [f64; 6] {
    // Content turn in SVG units: q -> o + L R L^-1 (q - o), with L and o
    // the linear part and origin of the page map.
    let o = map.apply(0.0, 0.0);
    let (ux, uy) = map.apply(1.0, 0.0);
    let (vx, vy) = map.apply(0.0, 1.0);
    let l = [ux - o.0, uy - o.1, vx - o.0, vy - o.1];
    let det = l[0] * l[3] - l[2] * l[1];
    let inv = [l[3] / det, -l[1] / det, -l[2] / det, l[0] / det];
    let (sin, cos) = angle.sin_cos();
    let mul = |m: [f64; 4], n: [f64; 4]| {
        [
            m[0] * n[0] + m[2] * n[1],
            m[1] * n[0] + m[3] * n[1],
            m[0] * n[2] + m[2] * n[3],
            m[1] * n[2] + m[3] * n[3],
        ]
    };
    let a = mul(mul(l, [cos, sin, -sin, cos]), inv);
    [
        a[0],
        a[1],
        a[2],
        a[3],
        o.0 - a[0] * o.0 - a[2] * o.1,
        o.1 - a[1] * o.0 - a[3] * o.1,
    ]
}

/// Build a standalone SVG document for one plot page.
pub fn build_svg(
    page: &PlotPage,
    fallback_plot_style: Option<&PlotStyleTable>,
) -> Result<String, String> {
    let paper_w = page.paper_w.max(1.0);
    let paper_h = page.paper_h.max(1.0);
    let plot_style = page.plot_style.as_ref().or(fallback_plot_style);
    let map = PageMap {
        paper_w,
        paper_h,
        scale: (page.scale as f64).max(1e-12),
        rotation_deg: page.rotation_deg,
    };
    let stamp = page.plot_stamp();
    // Lay the stamp out before snapshotting: the atlas keeps its UVs across
    // growth (tiles persist), so one snapshot taken after the stamp's layout
    // serves both the page quads and the stamp — no pre-stamp geometry to
    // keep alive.
    let stamp_wire = if page.options.text_as_outlines {
        stamp.as_ref().map(PlotStamp::wire)
    } else {
        None
    };
    let glyphs = if page.options.text_as_outlines {
        GlyphSnapshot::snapshot()
    } else {
        None
    };
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\"");
    out.push_str(&format!(
        " width=\"{}mm\" height=\"{}mm\" viewBox=\"0 0 {} {}\"",
        fmt(paper_w),
        fmt(paper_h),
        fmt(paper_w),
        fmt(paper_h)
    ));
    out.push_str(">\n<title>Open CAD Studio plot</title>\n");
    out.push_str("<rect x=\"0\" y=\"0\"");
    out.push_str(&format!(
        " width=\"{}\" height=\"{}\" fill=\"#ffffff\"/>\n",
        fmt(paper_w),
        fmt(paper_h)
    ));

    let clip = page.clip.and_then(|clip| plot_clip_rect(clip, &map));
    if let Some([x, y, w, h]) = clip {
        out.push_str(&format!(
            "<clipPath id=\"plot-clip\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></clipPath>\n",
            fmt(x), fmt(y), fmt(w), fmt(h)
        ));
    }

    let blend = if page.options.merge_lines {
        " style=\"mix-blend-mode:multiply\""
    } else {
        ""
    };
    out.push_str(&format!("<g{blend}"));
    if clip.is_some() {
        out.push_str(" clip-path=\"url(#plot-clip)\"");
    }
    out.push_str(" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n");

    let turned = page.content_rotation != 0.0;
    if turned {
        let [a, b, c, d, e, f] = content_turn(&map, page.content_rotation);
        out.push_str(&format!(
            "<g transform=\"matrix({} {} {} {} {} {})\">\n",
            fmt(a),
            fmt(b),
            fmt(c),
            fmt(d),
            fmt(e),
            fmt(f)
        ));
    }
    emit_page_content(&mut out, page, plot_style, &map, glyphs.as_ref())?;
    if turned {
        out.push_str("</g>\n");
    }

    out.push_str("</g>\n");
    if let Some(stamp) = stamp {
        let outlined = match (stamp_wire.as_ref(), glyphs.as_ref()) {
            (Some(wire), Some(glyphs)) => {
                out.push_str("<g stroke-linecap=\"round\" stroke-linejoin=\"round\">\n");
                let outlined = emit_text_outlines(
                    &mut out,
                    wire,
                    OutlineContext {
                        ox: 0.0,
                        oy: 0.0,
                        plot_style: None,
                        options: page.options,
                        map: &PageMap {
                            paper_w,
                            paper_h,
                            scale: 1.0,
                            rotation_deg: 0,
                        },
                        glyphs,
                    },
                );
                out.push_str("</g>\n");
                outlined
            }
            _ => false,
        };
        if !outlined {
            out.push_str(&stamp_element(&stamp, paper_h));
        }
    }
    out.push_str("</svg>\n");
    Ok(out)
}

// ── Page transform ─────────────────────────────────────────────────────────

/// Bakes the PDF page CTM (plot scale + 0/90/180/270° rotation) plus the SVG
/// Y-flip into one mapping from pre-transform paper millimetres to SVG units.
struct PageMap {
    paper_w: f64,
    paper_h: f64,
    scale: f64,
    rotation_deg: i32,
}

impl PageMap {
    fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let s = self.scale;
        let (xt, yt) = match self.rotation_deg {
            90 => (self.paper_w - s * y, s * x),
            180 => (self.paper_w - s * x, self.paper_h - s * y),
            270 => (s * y, self.paper_h - s * x),
            _ => (s * x, s * y),
        };
        (xt, self.paper_h - yt)
    }
}

// ── Draw-ordered emission (mirrors the PDF backend) ────────────────────────

/// The path of a polygonal viewport's clip; `None` where a corner has no place
/// on the page.
fn viewport_clip_path(ring: &[[f64; 2]], ox: f64, oy: f64, map: &PageMap) -> Option<String> {
    let mut d = String::new();
    for (idx, &[x, y]) in ring.iter().enumerate() {
        let (sx, sy) = map.apply(x + ox, y + oy);
        if !sx.is_finite() || !sy.is_finite() {
            return None;
        }
        d.push_str(&format!(
            "{} {} {} ",
            if idx == 0 { 'M' } else { 'L' },
            fmt(sx),
            fmt(sy)
        ));
    }
    d.push('Z');
    Some(d)
}

fn emit_page_content(
    out: &mut String,
    page: &PlotPage,
    plot_style: Option<&PlotStyleTable>,
    map: &PageMap,
    glyphs: Option<&GlyphSnapshot>,
) -> Result<(), String> {
    let content = &page.content;
    let (ox, oy) = (page.offset_x, page.offset_y);
    let options = page.options;
    let window = page.drawn_window();

    let mut plot_styles = ObjectPlotStyles::new(plot_style);
    let mut vp_clips: rustc_hash::FxHashMap<(usize, usize), String> =
        rustc_hash::FxHashMap::default();
    let mut gradients = 0;
    for group in DrawGroup::of(content) {
        let joined = group.joined_wires();
        let mut open_layer: Option<&str> = None;
        for item in group.items(&joined, options.text_as_outlines) {
            let layer = options.layer_attributes.then(|| item.layer(content)).flatten();
            let plot_style = item.plot_style(content, &mut plot_styles);
            let vp_clip_ring = item.wire().and_then(|wire| wire.plot_clip.as_deref());

            // Emit into a scratch string so the item can go into its drawing
            // layer's group (and optional polygonal viewport clip); items in
            // a row on one layer share a group.
            let mut rendered = String::new();
            match item {
                DrawItem::WireFill(wire) => {
                    emit_wire_fills(&mut rendered, &wire.wire, ox, oy, plot_style, options, map);
                }
                DrawItem::Hatch(hatch) => {
                    emit_hatch(&mut rendered, &mut gradients, hatch, ox, oy, plot_style, options, map)
                }
                DrawItem::Text(wire) => {
                    let outlined = glyphs.is_some_and(|glyphs| {
                        emit_text_outlines(
                            &mut rendered,
                            &wire.wire,
                            OutlineContext {
                                ox,
                                oy,
                                plot_style,
                                options,
                                map,
                                glyphs,
                            },
                        )
                    });
                    if !outlined {
                        emit_searchable_text(
                            &mut rendered,
                            &wire.wire,
                            ox,
                            oy,
                            plot_style,
                            options,
                            map,
                        );
                    }
                }
                DrawItem::Wire(wire) => {
                    emit_wire(&mut rendered, &wire.wire, ox, oy, plot_style, options, map, window)
                }
                DrawItem::Image(image) => emit_image(&mut rendered, image, ox, oy, options, map)?,
            };

            if layer != open_layer {
                if open_layer.is_some() {
                    out.push_str("</g>\n");
                }
                if let Some(layer) = layer {
                    out.push_str(&format!("<g data-layer=\"{}\">\n", xml_attr(layer)));
                }
                open_layer = layer;
            }
            if !rendered.is_empty() {
                if let Some(ring) = vp_clip_ring.filter(|r| r.len() >= 3) {
                    let key = (ring.as_ptr() as usize, ring.len());
                    let clip_id = match vp_clips.get(&key) {
                        Some(id) => Some(id.clone()),
                        None => {
                            let id = format!("vp-clip-{}", vp_clips.len());
                            viewport_clip_path(ring, ox, oy, map).map(|d| {
                                out.push_str(&format!(
                                    "<clipPath id=\"{id}\"><path d=\"{d}\" clip-rule=\"evenodd\"/></clipPath>\n"
                                ));
                                vp_clips.insert(key, id.clone());
                                id
                            })
                        }
                    };
                    if let Some(clip_id) = clip_id {
                        out.push_str(&format!("<g clip-path=\"url(#{clip_id})\">\n"));
                        out.push_str(&rendered);
                        out.push_str("</g>\n");
                    } else {
                        out.push_str(&rendered);
                    }
                } else {
                    out.push_str(&rendered);
                }
            }
        }
        if open_layer.is_some() {
            out.push_str("</g>\n");
        }
    }
    Ok(())
}

// ── Wires ────────────────────────────────────────────────────────────────────

/// Escapes a value for use inside an XML attribute (layer names are free-form
/// drawing text), stripping forbidden XML 1.0 control characters too.
fn xml_attr(value: &str) -> String {
    xml_escape(value)
}

/// How a wire's lines are drawn on the white sheet.
struct StrokeLook {
    color: [f32; 3],
    /// The plot style's pen in millimetres, where it gives one.
    lineweight: Option<f64>,
    cap: &'static str,
    join: &'static str,
}

fn stroke_look(wire: &WireModel, plot_style: Option<&PlotStyleTable>) -> StrokeLook {
    let [mut r, mut g, mut b, _] = wire.color;
    let mut lw_override_mm: Option<f64> = None;
    let mut screening = 1.0;
    let mut color_overridden = false;
    let mut cap = "round";
    let mut join = "round";
    if let Some(table) = plot_style {
        if wire.aci > 0 || table.is_stb {
            if let Some([cr, cg, cb]) = table.resolve_style_color(wire.aci) {
                [r, g, b] = [cr, cg, cb];
                color_overridden = true;
            }
            lw_override_mm = table.resolve_style_lineweight(wire.aci).map(|mm| mm as f64);
            screening = table.resolve_style_screening(wire.aci);
            if let Some(entry) = table.aci_entries.get(wire.aci as usize) {
                cap = match entry.end_style {
                    0 => "butt",
                    1 | 3 => "square",
                    _ => "round",
                };
                join = match entry.join_style {
                    0 => "miter",
                    1 | 3 => "bevel",
                    _ => "round",
                };
            }
        }
    }
    if !color_overridden {
        [r, g, b] = object_to_paper(wire.aci, [r, g, b]);
    }
    StrokeLook {
        color: screened_color([r, g, b], screening),
        lineweight: lw_override_mm,
        cap,
        join,
    }
}

/// The areas a tapered band covers and the lines of its segments without
/// width, as two paths.
fn taper_paths(
    pieces: Vec<crate::output::plot::TaperPiece>,
    place: &dyn Fn(glam::DVec2) -> String,
) -> (String, String) {
    let (mut areas, mut lines) = (String::new(), String::new());
    for piece in pieces {
        match piece {
            crate::output::plot::TaperPiece::Quad(quad) => {
                let [a, b, c, d] = quad.map(place);
                areas.push_str(&format!("M {a} L {b} L {c} L {d} Z "));
            }
            crate::output::plot::TaperPiece::Line(a, b) => {
                lines.push_str(&format!("M {} L {} ", place(a), place(b)));
            }
        }
    }
    (areas, lines)
}

/// The centre lines of a wide polyline's band.
fn band_path(wire: &WireModel, view_h: f64, place: &dyn Fn(glam::DVec2) -> String) -> String {
    let mut d = String::new();
    for path in crate::output::plot::band_paths(wire, view_h) {
        d.push_str(&format!("M {} ", place(path.start)));
        for (controls, end) in path.steps {
            match controls {
                Some([c1, c2]) => {
                    d.push_str(&format!("C {} {} {} ", place(c1), place(c2), place(end)))
                }
                None => d.push_str(&format!("L {} ", place(end))),
            }
        }
        if path.closed {
            d.push_str("Z ");
        }
    }
    d
}

/// A thin wire's lines and curves, placed by `at`; empty when none shows.
fn line_path(wire: &WireModel, view_h: f64, at: &dyn Fn(glam::DVec2) -> (f64, f64)) -> String {
    // NaN separates sub-paths (pen-up), like the PDF `flush_line` pass.
    let mut d = String::new();
    let mut pen_down = false;
    // A circle or arc is drawn as its curve, not as chords; a polyline's
    // pieces each start a path of their own.
    let spans = crate::output::plot::wire_arc_beziers(wire, view_h).unwrap_or_default();
    for (index, span) in spans.iter().enumerate() {
        let joined = index > 0 && spans[index - 1][3] == span[0];
        let [p0, c1, c2, p3] = span.map(at);
        if !joined {
            d.push_str(&format!("M {} {} ", fmt(p0.0), fmt(p0.1)));
        }
        d.push_str(&format!(
            "C {} {} {} {} {} {} ",
            fmt(c1.0),
            fmt(c1.1),
            fmt(c2.0),
            fmt(c2.1),
            fmt(p3.0),
            fmt(p3.1)
        ));
    }
    let chords = if spans.is_empty() { wire.points.as_slice() } else { &[] };
    for (pi, &[x, y, _]) in chords.iter().enumerate() {
        if x.is_nan() || y.is_nan() {
            pen_down = false;
            continue;
        }
        let p = wire.point_world(pi, view_h);
        let (sx, sy) = at(p.truncate());
        if !sx.is_finite() || !sy.is_finite() {
            pen_down = false;
            continue;
        }
        d.push_str(&format!(
            "{} {} {} ",
            if pen_down { 'L' } else { 'M' },
            fmt(sx),
            fmt(sy)
        ));
        pen_down = true;
    }
    d
}

#[allow(clippy::too_many_arguments)]
fn emit_wire(
    out: &mut String,
    wire: &WireModel,
    ox: f64,
    oy: f64,
    plot_style: Option<&PlotStyleTable>,
    options: PlotOptions,
    map: &PageMap,
    window: Option<[f64; 4]>,
) {
    let a = wire.color[3];
    if a < 0.01 {
        return;
    }
    if matches!(
        wire.name.as_str(),
        "__paper_boundary__" | "paper_printable_area"
    ) {
        return;
    }
    let StrokeLook {
        color,
        lineweight,
        cap,
        join,
    } = stroke_look(wire, plot_style);

    let s = map.scale;
    let physical = if options.object_lineweights {
        lineweight.unwrap_or(wire.line_weight_px as f64 * PX_TO_MM)
    } else {
        0.1 * PT_TO_MM
    }
    .max(0.1 * PT_TO_MM);
    let pen_mm = if options.scale_lineweights {
        physical * s
    } else {
        physical
    };
    let width_mm = if wire.world_width > 0.0 {
        wire.world_width as f64 * s
    } else {
        pen_mm
    };

    let opacity_attr = svg_opacity(a, options.transparency);

    let view_h = map.paper_h / s;
    let band = wire.world_width > 0.0;
    let place = |p: glam::DVec2| {
        let (x, y) = map.apply(p.x + ox, p.y + oy);
        format!("{} {}", fmt(x), fmt(y))
    };
    // A tapered band fills the area each segment covers; a segment without
    // width is a plain line at the pen weight.
    if band && !wire.taper_widths.is_empty() {
        let dot = linetype_dot_mm(true, pen_mm as f32);
        let pieces = crate::output::plot::taper_pieces(wire, view_h, s as f32, dot, window);
        let (areas, lines) = taper_paths(pieces, &place);
        let color = hex_color(color);
        if !areas.is_empty() {
            out.push_str(&format!(
                "<path d=\"{}\" fill=\"{color}\" stroke=\"none\"{opacity_attr}/>\n",
                areas.trim_end(),
            ));
        }
        if !lines.is_empty() {
            out.push_str(&format!(
                "<path d=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\"{opacity_attr}{}/>\n",
                lines.trim_end(),
                fmt(pen_mm.max(0.01)),
                non_scaling_stroke_attr(options),
            ));
        }
        return;
    }
    // Each dash is a path of its own: `stroke-dasharray` would lay the pattern
    // out from the start of the path, not as the screen does.
    let dot = linetype_dot_mm(band || cap == "butt", pen_mm as f32);
    if let Some(dashes) = crate::output::plot::dash_runs(wire, view_h, s as f32, dot, window) {
        let mut d = String::new();
        for run in dashes {
            for (index, p) in run.into_iter().enumerate() {
                d.push_str(if index == 0 { "M " } else { "L " });
                d.push_str(&place(p));
                d.push(' ');
            }
        }
        if !d.is_empty() {
            let (cap, join, non_scaling) = if band {
                ("butt", "miter", "")
            } else {
                (cap, join, non_scaling_stroke_attr(options))
            };
            out.push_str(&format!(
                "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\"{opacity_attr}{non_scaling}/>\n",
                d.trim_end(),
                hex_color(color),
                fmt(width_mm.max(0.01)),
            ));
        }
        return;
    }
    // A wide polyline's band is geometry: square ends and mitred corners,
    // whatever pen the plot style gives lines, and it scales with the drawing.
    if band {
        let d = band_path(wire, view_h, &place);
        if !d.is_empty() {
            out.push_str(&format!(
                "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"butt\" stroke-linejoin=\"miter\" stroke-miterlimit=\"10\"{opacity_attr}/>\n",
                d.trim_end(),
                hex_color(color),
                fmt(width_mm.max(0.01)),
            ));
        }
        return;
    }

    let d = line_path(wire, view_h, &|p| map.apply(p.x + ox, p.y + oy));
    if d.is_empty() {
        return;
    }
    out.push_str(&format!(
        "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\"{opacity_attr}{non_scaling}/>\n",
        d.trim_end(),
        hex_color(color),
        fmt(width_mm.max(0.01)),
        non_scaling = non_scaling_stroke_attr(options),
    ));
}

/// Solid triangle fills (SOLID fills, arrowheads, 2-D overlays).
fn emit_wire_fills(
    out: &mut String,
    wire: &WireModel,
    ox: f64,
    oy: f64,
    plot_style: Option<&PlotStyleTable>,
    options: PlotOptions,
    map: &PageMap,
) {
    if wire.fill_tris.is_empty() {
        return;
    }
    let [mut r, mut g, mut b, a] = wire.color;
    if a < 0.01 {
        return;
    }
    if wire
        .bg_adapt
        .as_deref()
        .is_some_and(|adapt| adapt.canvas_color)
    {
        [r, g, b] = [1.0, 1.0, 1.0];
    } else if !wire.fill_is_3d {
        // A face of a shaded view keeps the tones of its light.
        let mut screening = 1.0;
        let mut color_overridden = false;
        if let Some(table) = plot_style {
            if wire.aci > 0 || table.is_stb {
                if let Some(color) = table.resolve_style_color(wire.aci) {
                    [r, g, b] = color;
                    color_overridden = true;
                }
                screening = table.resolve_style_screening(wire.aci);
            }
        }
        if !color_overridden {
            [r, g, b] = object_to_paper(wire.aci, [r, g, b]);
        }
        [r, g, b] = screened_color([r, g, b], screening);
    }
    let mut d = String::new();
    for (ti, tri) in wire.fill_tris.as_chunks::<3>().0.iter().enumerate() {
        let mut pts = Vec::with_capacity(3);
        let mut ok = true;
        for (pi, &[x, y, _]) in tri.iter().enumerate() {
            let low = wire
                .fill_tris_low
                .get(ti * 3 + pi)
                .copied()
                .unwrap_or([0.0; 3]);
            let (sx, sy) = map.apply(x as f64 + low[0] as f64 + ox, y as f64 + low[1] as f64 + oy);
            if !sx.is_finite() || !sy.is_finite() {
                ok = false;
                break;
            }
            pts.push((sx, sy));
        }
        if !ok {
            continue;
        }
        d.push_str(&format!(
            "M {} {} L {} {} L {} {} Z ",
            fmt(pts[0].0),
            fmt(pts[0].1),
            fmt(pts[1].0),
            fmt(pts[1].1),
            fmt(pts[2].0),
            fmt(pts[2].1),
        ));
    }
    if d.is_empty() {
        return;
    }
    out.push_str(&format!(
        "<path d=\"{}\" fill=\"{}\" stroke=\"none\"{}/>\n",
        d.trim_end(),
        hex_color([r, g, b]),
        svg_opacity(a, options.transparency),
    ));
}

// ── Hatches / wipeouts ─────────────────────────────────────────────────────

/// The lines and dots of a pattern hatch, placed by `at`.
fn pattern_path(
    segments: &[[[f64; 2]; 2]],
    width_mm: f64,
    at: impl Fn(f64, f64) -> (f64, f64),
) -> String {
    let mut d = String::new();
    for [p, q] in segments {
        let (ax, ay) = at(p[0], p[1]);
        let (bx, by) = at(q[0], q[1]);
        if !(ax.is_finite() && ay.is_finite() && bx.is_finite() && by.is_finite()) {
            continue;
        }
        if (ax - bx).abs() < 1e-9 && (ay - by).abs() < 1e-9 {
            let rad = fmt((width_mm * 0.5).max(0.02));
            let diam = fmt(width_mm.max(0.04));
            d.push_str(&format!("M {x} {y} m -{rad} 0 a {rad} {rad} 0 1 0 {diam} 0 a {rad} {rad} 0 1 0 -{diam} 0 ", x = fmt(ax), y = fmt(ay)));
        } else {
            d.push_str(&format!(
                "M {} {} L {} {} ",
                fmt(ax),
                fmt(ay),
                fmt(bx),
                fmt(by)
            ));
        }
    }
    d
}

/// The rings of a hatch boundary, placed by `at`. Arcs among the chords are
/// written as curves (#3076).
fn boundary_path(hatch: &HatchModel, at: impl Fn(f64, f64) -> (f64, f64)) -> String {
    let (wox, woy) = (hatch.world_origin[0], hatch.world_origin[1]);
    let mut d = String::new();
    for ring in hatch.boundary.split(|p| p[0].is_nan() || p[1].is_nan()) {
        let points: Vec<glam::DVec2> = ring
            .iter()
            .map(|&[bx, by]| at(bx as f64 + wox, by as f64 + woy))
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .map(|(x, y)| glam::DVec2::new(x, y))
            .collect();
        let path = crate::output::plot::curved_ring(&points);
        let mut index = 0;
        while index < path.len() {
            let (point, _) = path[index];
            if index == 0 {
                d.push_str(&format!("M {} {} ", fmt(point.x), fmt(point.y)));
                index += 1;
            } else if path[index].1 && index + 2 < path.len() {
                let (c2, end) = (path[index + 1].0, path[index + 2].0);
                d.push_str(&format!(
                    "C {} {} {} {} {} {} ",
                    fmt(point.x),
                    fmt(point.y),
                    fmt(c2.x),
                    fmt(c2.y),
                    fmt(end.x),
                    fmt(end.y)
                ));
                index += 3;
            } else {
                d.push_str(&format!("L {} {} ", fmt(point.x), fmt(point.y)));
                index += 1;
            }
        }
        if !path.is_empty() {
            d.push_str("Z ");
        }
    }
    d
}

/// `gradients` counts the gradients of the page, each of which has a name.
#[allow(clippy::too_many_arguments)]
fn emit_hatch(
    out: &mut String,
    gradients: &mut usize,
    hatch: &HatchModel,
    ox: f64,
    oy: f64,
    plot_style: Option<&PlotStyleTable>,
    options: PlotOptions,
    map: &PageMap,
) {
    if hatch.boundary.is_empty() {
        return;
    }
    let is_wipeout = hatch.name == "WIPEOUT_FILL";
    let [mut r, mut g, mut b, a] = hatch.color;
    if a < 0.01 {
        return;
    }
    let mut screening = 1.0;
    let mut lw_override_mm: Option<f64> = None;
    let mut color_overridden = false;
    // A gradient's colours are true colours: a colour-dependent table does not
    // map them, and its white plots white, as in the PDF.
    let is_gradient = matches!(hatch.pattern, HatchPattern::Gradient { .. });
    if !is_wipeout {
        if let Some(table) = plot_style {
            if table.is_stb || (hatch.aci > 0 && !is_gradient) {
                if let Some([cr, cg, cb]) = table.resolve_style_color(hatch.aci) {
                    [r, g, b] = [cr, cg, cb];
                    color_overridden = true;
                }
                screening = table.resolve_style_screening(hatch.aci);
                lw_override_mm = table.resolve_style_lineweight(hatch.aci).map(|mm| mm as f64);
            }
        }
    }
    if is_wipeout {
        [r, g, b] = [1.0, 1.0, 1.0];
    } else if !color_overridden
        && hatch.aci != 0
        && !(hatch.aci == 7 && matches!(hatch.pattern, HatchPattern::Solid))
        && !is_gradient
    {
        [r, g, b] = index_to_paper(hatch.aci, [r, g, b]);
    }
    [r, g, b] = screened_color([r, g, b], screening);

    if matches!(hatch.pattern, HatchPattern::Pattern(_)) {
        let s = map.scale;
        let physical = if options.object_lineweights {
            lw_override_mm.unwrap_or(hatch.line_weight_px as f64 * PX_TO_MM)
        } else {
            0.1 * PT_TO_MM
        }
        .max(0.1 * PT_TO_MM);
        let width_mm = if options.scale_lineweights {
            physical * s
        } else {
            physical
        };
        let fine = crate::output::plot::hatch_with_fine_arcs(hatch);
        let segments = fine.as_ref().unwrap_or(hatch).pattern_segments_for_plot();
        if segments.is_empty() {
            return;
        }
        let d = pattern_path(&segments, width_mm, |x, y| map.apply(x + ox, y + oy));
        if d.is_empty() {
            return;
        }
        out.push_str(&format!(
            "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"{}{non_scaling}/>\n",
            d.trim_end(),
            hex_color([r, g, b]),
            fmt(width_mm.max(0.01)),
            svg_opacity(a, options.transparency),
            non_scaling = non_scaling_stroke_attr(options),
        ));
        return;
    }

    // A plot style colour paints the whole fill.
    let mut gradient = None;
    if let (HatchPattern::Gradient { color2, .. }, false) = (&hatch.pattern, color_overridden) {
        let second = screened_color([color2[0], color2[1], color2[2]], screening);
        gradient = GradientRun::of(hatch, [[r, g, b], second]);
        // Without a frame to run across, the middle colour.
        [r, g, b] = [
            (r + second[0]) * 0.5,
            (g + second[1]) * 0.5,
            (b + second[2]) * 0.5,
        ];
    }

    let d = boundary_path(hatch, |x, y| map.apply(x + ox, y + oy));
    if d.is_empty() {
        return;
    }
    let opacity = svg_opacity(a, options.transparency);
    let mut fill = hex_color([r, g, b]);
    if let Some(run) = gradient {
        let id = format!("gradient-{gradients}");
        *gradients += 1;
        let place = |[u, w]: [f64; 2]| {
            let [x, y] = run.frame.local(u, w);
            map.apply(x + hatch.world_origin[0] + ox, y + hatch.world_origin[1] + oy)
        };
        if !gradient_element(out, &id, &run, map.scale, place) {
            // A shape SVG has no gradient for: its steps, cut to the outline.
            out.push_str(&format!(
                "<clipPath id=\"{id}\"><path d=\"{}\" clip-rule=\"evenodd\"/></clipPath>\n\
                 <g clip-path=\"url(#{id})\" stroke=\"none\"{opacity}>\n",
                d.trim_end(),
            ));
            for (outline, color) in run.steps(map.scale) {
                let points: Vec<String> = outline
                    .into_iter()
                    .map(|point| {
                        let (x, y) = place(point);
                        format!("{},{}", fmt(x), fmt(y))
                    })
                    .collect();
                out.push_str(&format!(
                    "<polygon points=\"{}\" fill=\"{}\"/>\n",
                    points.join(" "),
                    hex_color(color),
                ));
            }
            out.push_str("</g>\n");
            return;
        }
        fill = format!("url(#{id})");
    }
    out.push_str(&format!(
        "<path d=\"{}\" fill=\"{fill}\" fill-rule=\"evenodd\" stroke=\"none\"{opacity}/>\n",
        d.trim_end(),
    ));
}

/// The gradient element `id` for `run`, whose frame `place` puts on the page
/// at `scale`. False, and nothing written, for contours that are neither
/// straight lines nor circles.
fn gradient_element(
    out: &mut String,
    id: &str,
    run: &GradientRun,
    scale: f64,
    place: impl Fn([f64; 2]) -> (f64, f64),
) -> bool {
    // Stops to follow the sine the colours rise by, within one part in 200.
    const STOPS: usize = 8;
    let shares = (0..=STOPS).map(|stop| stop as f64 / STOPS as f64);
    // Each stop is where it stands on the element's way, and its share.
    let (name, stops): (_, Vec<(f64, f64)>) = match run.contours {
        GradientContours::Lines { start, peak, end } => {
            let ((x1, y1), (x2, y2)) = (place([start, 0.0]), place([end, 0.0]));
            let ends =
                format!("x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"", fmt(x1), fmt(y1), fmt(x2), fmt(y2));
            out.push_str(&format!(
                "<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" {ends}>"
            ));
            let stops = if end > peak {
                let top = (peak - start) / (end - start);
                let down = shares.clone().rev().skip(1);
                shares
                    .map(|share| (top * share, share))
                    .chain(down.map(|share| (1.0 - (1.0 - top) * share, share)))
                    .collect()
            } else {
                vec![(0.0, 0.0), (1.0, 1.0)]
            };
            ("linearGradient", stops)
        }
        GradientContours::Circles { center, radius } => {
            let (x, y) = place(center);
            out.push_str(&format!(
                "<radialGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" \
                 cx=\"{}\" cy=\"{}\" r=\"{}\">",
                fmt(x),
                fmt(y),
                fmt(radius * scale)
            ));
            ("radialGradient", shares.rev().map(|share| (1.0 - share, share)).collect())
        }
        GradientContours::Parabolas { .. } => return false,
    };
    for (offset, share) in stops {
        out.push_str(&format!(
            "<stop offset=\"{}\" stop-color=\"{}\"/>",
            fmt(offset),
            hex_color(run.color(share))
        ));
    }
    out.push_str(&format!("</{name}>\n"));
    true
}

// ── Optional text as vector outlines ───────────────────────────────────────

use crate::scene::text::glyph_to_world;

/// The atlas' export snapshot, shared with the PDF text path — the quad
/// maths (uv key, plane mapping, glyph units) lives in
/// [`crate::scene::text::glyph_to_world`].
type GlyphSnapshot = glyph_to_world::GlyphSnapshot;

/// `None` rejects a non-finite alpha; `Some(false)` is intentionally invisible.
/// Both the preflight and emission passes use this exact classification.
fn outline_visibility(alpha: f32) -> Option<bool> {
    alpha.is_finite().then_some(alpha >= 0.01)
}

fn outline_path(paths: &mut Vec<(String, String)>, style: String) -> &mut String {
    if paths.last().is_none_or(|(current, _)| current != &style) {
        paths.push((style, String::new()));
    }
    let last = paths.len() - 1;
    &mut paths[last].1
}

struct OutlineContext<'a> {
    ox: f64,
    oy: f64,
    plot_style: Option<&'a PlotStyleTable>,
    options: PlotOptions,
    map: &'a PageMap,
    glyphs: &'a GlyphSnapshot,
}

/// Validate one visible quad and all geometry it would emit. This runs for the
/// whole wire before anything is appended, so one malformed glyph cannot leave
/// a partial label or suppress the searchable fallback.
fn outline_quad_is_valid(
    quad: &[crate::scene::pipeline::text_gpu::TextVertex; 4],
    glyphs: &GlyphSnapshot,
    ox: f64,
    oy: f64,
    map: &PageMap,
) -> bool {
    use crate::scene::text::glyph_to_world::QuadBasis;

    let vertex_xy = |vertex: &crate::scene::pipeline::text_gpu::TextVertex| {
        [
            vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
            vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
        ]
    };
    let corners = [0, 1, 2, 3].map(|index| vertex_xy(&quad[index]));
    if corners
        .iter()
        .flatten()
        .any(|coordinate| !coordinate.is_finite())
    {
        return false;
    }
    let page_point = |point: [f64; 2]| map.apply(point[0] + ox, point[1] + oy);
    if corners
        .iter()
        .map(|&point| page_point(point))
        .any(|(x, y)| !x.is_finite() || !y.is_finite())
    {
        return false;
    }

    let key = glyph_to_world::quad_uv_key(quad);
    if key == glyphs.solid_key {
        return true;
    }
    let Some(glyph) = glyphs.glyph(key) else {
        return false;
    };
    if !glyph
        .plane_min
        .iter()
        .chain(glyph.plane_max.iter())
        .all(|v| v.is_finite())
    {
        return false;
    }
    let Some(basis) = QuadBasis::of(quad, glyph) else {
        return false;
    };
    let valid_glyph_point = |point: &[f32; 2]| {
        if !point.iter().all(|coordinate| coordinate.is_finite()) {
            return false;
        }
        let (x, y) = page_point(basis.world(point));
        x.is_finite() && y.is_finite()
    };
    if !glyph.fill_tris.is_empty() {
        glyph.fill_tris.len().is_multiple_of(3) && glyph.fill_tris.iter().all(valid_glyph_point)
    } else {
        // Empty substrokes carry no geometry; a one-point stroke is a visible
        // dot and is emitted as a zero-length round-cap segment below.
        glyph.strokes.iter().any(|stroke| !stroke.is_empty())
            && glyph
                .strokes
                .iter()
                .all(|stroke| stroke.iter().all(valid_glyph_point))
    }
}

/// The halos of a text's glyphs, before any of them.
fn push_halos(
    paths: &mut Vec<(String, String)>,
    wire: &WireModel,
    context: &OutlineContext,
    color_of: &dyn Fn(&[crate::scene::pipeline::text_gpu::TextVertex; 4]) -> [f32; 3],
    pen_of: &dyn Fn(&crate::scene::text::sdf_atlas::GlyphExport) -> f64,
) {
    let map_page = context.map;
    let quads = glyph_to_world::wire_quads(wire);
    for quad in quads.filter(|quad| outline_visibility(quad[0].color[3]) == Some(true)) {
        // A line under or through the text has none.
        let Some(glyph) = context.glyphs.glyph(glyph_to_world::quad_uv_key(quad)) else {
            continue;
        };
        let Some(basis) = glyph_to_world::QuadBasis::of(quad, glyph) else {
            continue;
        };
        let halo = plot::glyph_halo(&basis, glyph, plot::HALO_MM / map_page.scale);
        let pen = if halo.outline { 0.0 } else { pen_of(glyph) };
        let style = format!(
            "fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"",
            hex_color(plot::halo_tone(color_of(quad))),
            fmt(pen + 2.0 * halo.reach * map_page.scale),
        );
        let d = outline_path(paths, style);
        for line in &halo.lines {
            for (index, &[x, y]) in line.iter().enumerate() {
                let (x, y) = map_page.apply(x + context.ox, y + context.oy);
                d.push_str(&format!("{} {} {} ", if index == 0 { 'M' } else { 'L' }, fmt(x), fmt(y)));
            }
        }
    }
}

/// The triangles of a filled glyph, placed by `at`.
fn push_filled_glyph(
    d: &mut String,
    glyph: &crate::scene::text::sdf_atlas::GlyphExport,
    at: impl Fn([f32; 2]) -> (f64, f64),
) {
    for triangle in glyph.fill_tris.as_chunks::<3>().0 {
        let points = triangle
            .iter()
            .map(|&point| at(point))
            .collect::<Vec<_>>();
        d.push_str(&format!(
            "M {} {} L {} {} L {} {} Z ",
            fmt(points[0].0),
            fmt(points[0].1),
            fmt(points[1].0),
            fmt(points[1].1),
            fmt(points[2].0),
            fmt(points[2].1),
        ));
    }
}

/// The pen strokes of a glyph, placed by `at`.
fn push_glyph_strokes(
    d: &mut String,
    glyph: &crate::scene::text::sdf_atlas::GlyphExport,
    at: impl Fn([f32; 2]) -> (f64, f64),
) {
    for stroke in &glyph.strokes {
        if stroke.is_empty() {
            continue;
        }
        for (index, &point) in stroke.iter().enumerate() {
            let (x, y) = at(point);
            d.push_str(&format!(
                "{} {} {} ",
                if index == 0 { 'M' } else { 'L' },
                fmt(x),
                fmt(y)
            ));
        }
        if stroke.len() == 1 {
            let (x, y) = at(stroke[0]);
            d.push_str(&format!("L {} {} ", fmt(x), fmt(y)));
        }
    }
}

/// Re-emit the placed SDF quads as font-independent vector paths. Returns false
/// before emitting anything when any visible glyph or mapped point is unusable,
/// so the caller keeps the complete searchable `<text>` fallback.
fn emit_text_outlines(out: &mut String, wire: &WireModel, context: OutlineContext) -> bool {
    let verts = &wire.text_verts;
    if verts.is_empty() || !verts.len().is_multiple_of(4) {
        return false;
    }
    for quad in glyph_to_world::wire_quads(wire) {
        match outline_visibility(quad[0].color[3]) {
            None => return false,
            Some(false) => continue,
            Some(true) => {}
        }
        if !outline_quad_is_valid(quad, context.glyphs, context.ox, context.oy, context.map) {
            return false;
        }
    }

    let mut ctb_color = None;
    let mut lw_override_mm = None;
    let mut screening = 1.0;
    if let Some(table) = context.plot_style {
        if wire.aci > 0 || table.is_stb {
            ctb_color = table.resolve_style_color(wire.aci);
            screening = table.resolve_style_screening(wire.aci);
            if context.options.object_lineweights {
                lw_override_mm = table.resolve_style_lineweight(wire.aci).map(|mm| mm as f64);
            }
        }
    }
    let options = context.options;
    let map_page = context.map;
    // Coalesce only adjacent equal styles. Global grouping would reorder
    // overlapping glyphs when inline colors change within one text run.
    let mut paths = Vec::<(String, String)>::new();

    let color_of = |quad: &[crate::scene::pipeline::text_gpu::TextVertex; 4]| {
        let rgb = ctb_color.unwrap_or_else(|| {
            let raw = [quad[0].color[0], quad[0].color[1], quad[0].color[2]];
            object_to_paper(wire.aci, raw)
        });
        screened_color(rgb, screening)
    };
    // The pen of the object's lines: the plot style's, else its own.
    let pen_of = |glyph: &crate::scene::text::sdf_atlas::GlyphExport| {
        let physical = if options.object_lineweights {
            lw_override_mm.unwrap_or(wire.line_weight_px as f64 * PX_TO_MM)
        } else {
            0.0
        }
        .max(0.1 * PT_TO_MM);
        let bold = if glyph.bold { 1.7 } else { 1.0 };
        if options.scale_lineweights {
            physical * bold * map_page.scale
        } else {
            physical * bold
        }
    };
    if wire.text_halo() {
        push_halos(&mut paths, wire, &context, &color_of, &pen_of);
    }

    for quad in glyph_to_world::wire_quads(wire) {
        let a = quad[0].color[3];
        match outline_visibility(a) {
            None => return false,
            Some(false) => continue,
            Some(true) => {}
        }
        let color = color_of(quad);
        let opacity = svg_opacity(a, options.transparency);
        let fill_style = || {
            format!(
                "fill=\"{}\" fill-rule=\"nonzero\" stroke=\"none\"{}",
                hex_color(color),
                opacity
            )
        };

        // Quad corners are [bl, br, tr, tl]. Work in f64 until the
        // final page mapping so UTM-scale text keeps its local glyph detail.
        let page_point =
            |point: [f64; 2]| map_page.apply(point[0] + context.ox, point[1] + context.oy);
        let key = glyph_to_world::quad_uv_key(quad);
        if let Some(glyph) = context.glyphs.glyph(key) {
            let Some(basis) = glyph_to_world::QuadBasis::of(quad, glyph) else {
                // Defensive only: preflight rejects this before any output.
                return false;
            };
            let glyph_point = |point: [f32; 2]| basis.world(&point);
            if !glyph.fill_tris.is_empty() {
                let d = outline_path(&mut paths, fill_style());
                push_filled_glyph(d, glyph, |point| page_point(glyph_point(point)));
            } else {
                let style = format!(
                    "fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"{}{}",
                    hex_color(color),
                    fmt(pen_of(glyph)),
                    opacity,
                    non_scaling_stroke_attr(options)
                );
                let d = outline_path(&mut paths, style);
                push_glyph_strokes(d, glyph, |point| page_point(glyph_point(point)));
            }
        } else if key == context.glyphs.solid_key {
            // Atlas solid tile: underline, overline, and strike decorations.
            let corner = |index: usize| {
                let v = &quad[index];
                [
                    v.pos[0] as f64 + v.pos_low[0] as f64,
                    v.pos[1] as f64 + v.pos_low[1] as f64,
                ]
            };
            let points = [corner(0), corner(1), corner(2), corner(3)].map(page_point);
            outline_path(&mut paths, fill_style()).push_str(&format!(
                "M {} {} L {} {} L {} {} L {} {} Z ",
                fmt(points[0].0),
                fmt(points[0].1),
                fmt(points[1].0),
                fmt(points[1].1),
                fmt(points[2].0),
                fmt(points[2].1),
                fmt(points[3].0),
                fmt(points[3].1),
            ));
        } else {
            // Defensive only: preflight rejects this before any output.
            return false;
        }
    }

    for (style, d) in paths {
        if !d.is_empty() {
            out.push_str(&format!("<path d=\"{}\" {style}/>\n", d.trim_end()));
        }
    }
    true
}

// ── Searchable text as visible <text> ──────────────────────────────────────

fn emit_searchable_text(
    out: &mut String,
    wire: &WireModel,
    ox: f64,
    oy: f64,
    plot_style: Option<&PlotStyleTable>,
    options: PlotOptions,
    map: &PageMap,
) {
    let mut ctb_color: Option<[f32; 3]> = None;
    let mut screening = 1.0;
    if let Some(table) = plot_style {
        if wire.aci > 0 || table.is_stb {
            ctb_color = table.resolve_style_color(wire.aci);
            screening = table.resolve_style_screening(wire.aci);
        }
    }
    for run in &wire.searchable_text {
        if run.text.is_empty() || run.height <= 0.0 || !run.height.is_finite() {
            continue;
        }
        let rgb = ctb_color.unwrap_or_else(|| {
            let raw = [run.color[0], run.color[1], run.color[2]];
            object_to_paper(wire.aci, raw)
        });
        let [r, g, b] = screened_color(rgb, screening);
        let (sx, sy) = map.apply(run.origin[0] + ox, run.origin[1] + oy);
        if !sx.is_finite() || !sy.is_finite() {
            continue;
        }
        // Cap height → em size, then the page scale baked in like the PDF CTM.
        let size_mm = (run.height as f64 * map.scale / HELVETICA_CAP_RATIO).max(0.1);
        let turn = f64::from(run.rotation) + f64::from(map.rotation_deg).to_radians();
        let rotate = if run.mirrored || run.shear.abs() > 1e-4 {
            // The page's Y goes down: the baseline, then the way down a letter.
            let (sin, cos) = turn.sin_cos();
            let (side, lean) = (if run.mirrored { -1.0 } else { 1.0 }, f64::from(run.shear));
            format!(
                " transform=\"translate({} {}) matrix({} {} {} {} 0 0) translate({} {})\"",
                fmt(sx),
                fmt(sy),
                fine(cos),
                fine(-sin),
                fine(sin * side - cos * lean),
                fine(cos * side + sin * lean),
                fmt(-sx),
                fmt(-sy),
            )
        } else if turn.abs() > 1e-7 {
            format!(" transform=\"rotate({} {} {})\"", fmt(-turn.to_degrees()), fmt(sx), fmt(sy))
        } else {
            String::new()
        };
        // As wide as it is drawn, whatever font a viewer has for it.
        let width = f64::from(run.adv_width) * map.scale;
        let length = if width.is_finite() && width > 0.0 && run.text.chars().nth(1).is_some() {
            format!(" textLength=\"{}\" lengthAdjust=\"spacingAndGlyphs\"", fmt(width))
        } else {
            String::new()
        };
        let weight = if run.bold {
            " font-weight=\"bold\""
        } else {
            ""
        };
        let halo = if wire.text_halo() {
            let unit_mm = f64::from(run.height) * map.scale / 9.0;
            format!(
                " stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"butt\" paint-order=\"stroke\"",
                hex_color(plot::halo_tone([r, g, b])),
                fmt(2.0 * unit_mm.min(plot::HALO_MM)),
            )
        } else {
            String::new()
        };
        out.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" font-size=\"{}\"{length}{rotate}{weight}{halo} fill=\"{}\" font-family=\"{}\"{opacity}>{text}</text>\n",
            fmt(sx),
            fmt(sy),
            fmt(size_mm),
            hex_color([r, g, b]),
            xml_escape(&svg_font_family(&run.font)),
            opacity = svg_opacity(run.color[3], options.transparency),
            text = xml_escape(&run.text),
        ));
    }
}

pub(crate) fn svg_font_family(name: &str) -> String {
    let trimmed = name.trim();
    // Resolved SHX identities can carry a legacy code page and a big-font
    // path; neither belongs in an SVG font-family attribute.
    let trimmed = trimmed
        .split([
            crate::scene::text::font_face::BIG_FONT_SEP,
            crate::scene::text::font_face::CODE_PAGE_SEP,
        ])
        .next()
        .unwrap_or(trimmed)
        .trim();
    if trimmed.is_empty() {
        return "sans-serif".to_string();
    }
    // SHX names (`txt`, `romans`) are stroke fonts with no SVG equivalent.
    if !trimmed.contains([' ', '-', '_']) && trimmed.chars().all(|c| c.is_ascii_lowercase()) {
        return "sans-serif".to_string();
    }
    format!("{trimmed}, sans-serif")
}

// ── Images ─────────────────────────────────────────────────────────────────

fn emit_image(
    out: &mut String,
    plot: &PlotImage,
    ox: f64,
    oy: f64,
    options: PlotOptions,
    map: &PageMap,
) -> Result<(), String> {
    let image = &plot.image;
    let expected = (image.width as usize)
        .checked_mul(image.height as usize)
        .and_then(|n| n.checked_mul(4));
    if image.width == 0 || image.height == 0 || expected != Some(image.pixels.len()) {
        return Err("Cannot plot bitmap: dimensions do not match its RGBA pixels.".into());
    }
    if image.verts.len() < 3 || !image.verts.len().is_multiple_of(3) {
        return Err("Cannot plot bitmap: incomplete triangle geometry.".into());
    }
    if options.transparency && image.opacity <= 0.0 {
        return Ok(());
    }
    let to_svg = |high: [f32; 3], low: [f32; 3]| {
        map.apply(
            high[0] as f64 + low[0] as f64 + ox,
            high[1] as f64 + low[1] as f64 + oy,
        )
    };
    let corners: [[f64; 2]; 4] = std::array::from_fn(|i| {
        let (x, y) = to_svg(image.corners[i], image.corners_low[i]);
        [x, y]
    });
    if !corners.iter().flatten().all(|v| v.is_finite())
        || !image.verts.iter().all(|v| {
            let (x, y) = to_svg(v.pos, v.pos_low);
            x.is_finite() && y.is_finite() && v.uv.iter().all(|c| c.is_finite())
        })
        || !plot
            .clips
            .iter()
            .all(|ring| ring.len() >= 3 && ring.iter().flatten().all(|v| v.is_finite()))
        || !image.opacity.is_finite()
    {
        return Err("Cannot plot bitmap: invalid coordinates, clip boundary, or opacity.".into());
    }

    let mut rgba: Vec<u8> = image.pixels.as_ref().clone();
    if !image.use_alpha {
        rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|px| px[3] = 255);
    }
    let png = {
        let img = image::RgbaImage::from_raw(image.width, image.height, rgba)
            .ok_or("Cannot plot bitmap: pixel buffer mismatch.")?;
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png)
            .map_err(|e| format!("Cannot plot bitmap: PNG encode failed: {e}"))?;
        buf.into_inner()
    };
    let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &png);

    // Pixel space (u right, v down from the top row) onto the quad. Affine fit
    // through top-left / top-right / bottom-left; perspective quads keep the
    // corner fit (same approximation the PDF backend documents).
    let w = image.width as f64;
    let h = image.height as f64;
    let (p0, p2, p3) = (corners[0], corners[2], corners[3]);
    let a = (p2[0] - p3[0]) / w;
    let b = (p2[1] - p3[1]) / w;
    let c = (p0[0] - p3[0]) / h;
    let d = (p0[1] - p3[1]) / h;
    if ![a, b, c, d].iter().all(|v| v.is_finite()) {
        return Err("Cannot plot bitmap: degenerate placement.".into());
    }
    let opacity = plot.plotted_opacity(options.transparency);
    let opacity_attr = if opacity < 1.0 {
        format!(" opacity=\"{}\"", fmt(f64::from(opacity)))
    } else {
        String::new()
    };
    // What cuts the picture: the outlines of the blocks and the viewport it is
    // in, and its own clip, as the triangles of what that one shows. A clip path
    // shows what any of its shapes holds, so each cut has one of its own, and
    // they go one in the other.
    let ring_path = |ring: &mut dyn Iterator<Item = (f64, f64)>| {
        let mut d = String::new();
        for (i, (x, y)) in ring.enumerate() {
            let step = if i == 0 { 'M' } else { 'L' };
            d.push_str(&format!("{step} {} {} ", fmt(x), fmt(y)));
        }
        d + "Z"
    };
    let mut cuts: Vec<String> = plot
        .clips
        .iter()
        .map(|ring| ring_path(&mut ring.iter().map(|p| map.apply(p[0] + ox, p[1] + oy))))
        .collect();
    let area = |[a, b, c]: [[f64; 2]; 3]| {
        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs()
    };
    let shown: Vec<[[f64; 2]; 3]> = image
        .verts
        .as_chunks::<3>()
        .0
        .iter()
        .map(|triangle| {
            std::array::from_fn(|i| {
                let (x, y) = to_svg(triangle[i].pos, triangle[i].pos_low);
                [x, y]
            })
        })
        .collect();
    let [c0, c1, c2, c3] = corners;
    let whole = area([c0, c1, c2]) + area([c0, c2, c3]);
    if shown.iter().copied().map(area).sum::<f64>() < whole * (1.0 - 1.0e-6) {
        let triangles: Vec<String> = shown
            .iter()
            .map(|triangle| ring_path(&mut triangle.iter().map(|&[x, y]| (x, y))))
            .collect();
        cuts.push(triangles.join(" "));
    }
    for cut in &cuts {
        static CLIP_SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = CLIP_SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // Even-odd: the outline of a block with a part cut out of it goes
        // around that part too.
        out.push_str(&format!(
            "<clipPath id=\"img-clip-{id}\"><path d=\"{cut}\" clip-rule=\"evenodd\"/></clipPath>\n\
             <g clip-path=\"url(#img-clip-{id})\">\n"
        ));
    }
    out.push_str(&format!(
        "<image x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"none\" href=\"data:image/png;base64,{b64}\" transform=\"matrix({} {} {} {} {} {})\"{opacity_attr}/>\n",
        fmt(a), fmt(b), fmt(c), fmt(d), fmt(p3[0]), fmt(p3[1]),
    ));
    out.push_str(&"</g>\n".repeat(cuts.len()));
    Ok(())
}

// ── Colour / dash / formatting helpers ─────────────────────────────────────

/// The colour screened towards white. Transparency is not in it: an element
/// carries that as its opacity.
pub(super) fn screened_color(rgb: [f32; 3], screening: f32) -> [f32; 3] {
    rgb.map(|channel| 1.0 - (1.0 - channel) * screening.clamp(0.0, 1.0))
}

fn hex_color([r, g, b]: [f32; 3]) -> String {
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", channel(r), channel(g), channel(b))
}

fn svg_opacity(alpha: f32, transparency: bool) -> String {
    if transparency && alpha < 1.0 && alpha.is_finite() {
        format!(" opacity=\"{}\"", fmt(alpha.clamp(0.0, 1.0) as f64))
    } else {
        String::new()
    }
}

/// The stamp as a text element, in the format's own sans-serif unless a font
/// was chosen.
fn stamp_element(stamp: &PlotStamp, paper_h: f64) -> String {
    let (x, y) = (fmt(stamp.at[0]), fmt(paper_h - stamp.at[1]));
    let family = if stamp.font.is_empty() { "sans-serif" } else { stamp.font.as_str() };
    let turn = if stamp.vertical { format!(" transform=\"rotate(-90 {x} {y})\"") } else { String::new() };
    format!(
        "<text x=\"{x}\" y=\"{y}\" font-size=\"{}\" fill=\"#404040\" font-family=\"{}\"{turn}>{}</text>\n",
        fmt(stamp.height),
        xml_escape(family),
        xml_escape(&stamp.label),
    )
}

/// Compact number formatting: up to 3 decimals, no trailing zeros.
fn fmt(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    if v.abs() < 0.0005 {
        return "0".to_string();
    }
    let rounded = (v * 1000.0).round() / 1000.0;
    let s = format!("{rounded:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A part of a transform matrix: six decimals, as it is multiplied by a length.
fn fine(v: f64) -> String {
    let s = format!("{:.6}", if v.abs() < 5e-7 { 0.0 } else { v });
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Escape markup and replace code points that XML 1.0 forbids outright.
/// Character references do not help for those code points: even `&#x2;` is
/// invalid XML, so the replacement character is the only representable marker.
pub(crate) fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // XML 1.0 Char permits tab/LF/CR, U+20–D7FF, E000–FFFD, and
            // U+10000–10FFFF. Rust strings cannot contain surrogate code
            // points, so only these ranges need rejecting here.
            '\u{0}'..='\u{8}'
            | '\u{b}'..='\u{c}'
            | '\u{e}'..='\u{1f}'
            | '\u{fffe}'..='\u{ffff}' => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests;
