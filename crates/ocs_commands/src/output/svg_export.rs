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
use crate::output::plot::{self, GradientRun, PlotImage, PlotOptions, PlotPage, PlotWire};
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

    let mut clip_id: Option<String> = None;
    if let Some((cx, cy, cw, ch)) = page.clip {
        // Same pre-transform space as the PDF clip path: map the corners and
        // take the bounds (rotation keeps axis-alignment for 0/90/180/270).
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
        if x1 > x0
            && y1 > y0
            && x0.is_finite()
            && y0.is_finite()
            && x1.is_finite()
            && y1.is_finite()
        {
            out.push_str(&format!(
                "<clipPath id=\"plot-clip\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></clipPath>\n",
                fmt(x0), fmt(y0), fmt(x1 - x0), fmt(y1 - y0)
            ));
            clip_id = Some("plot-clip".to_string());
        }
    }

    let blend = if page.options.merge_lines {
        " style=\"mix-blend-mode:multiply\""
    } else {
        ""
    };
    out.push_str(&format!("<g{blend}"));
    if let Some(id) = &clip_id {
        out.push_str(&format!(" clip-path=\"url(#{id})\""));
    }
    out.push_str(" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n");

    let turned = page.content_rotation != 0.0;
    if turned {
        // Content turn in SVG units: q -> o + L R L^-1 (q - o), with L and o
        // the linear part and origin of the page map.
        let o = map.apply(0.0, 0.0);
        let (ux, uy) = map.apply(1.0, 0.0);
        let (vx, vy) = map.apply(0.0, 1.0);
        let l = [ux - o.0, uy - o.1, vx - o.0, vy - o.1];
        let det = l[0] * l[3] - l[2] * l[1];
        let inv = [l[3] / det, -l[1] / det, -l[2] / det, l[0] / det];
        let (sin, cos) = page.content_rotation.sin_cos();
        let mul = |m: [f64; 4], n: [f64; 4]| {
            [
                m[0] * n[0] + m[2] * n[1],
                m[1] * n[0] + m[3] * n[1],
                m[0] * n[2] + m[2] * n[3],
                m[1] * n[2] + m[3] * n[3],
            ]
        };
        let a = mul(mul(l, [cos, sin, -sin, cos]), inv);
        let e = (o.0 - a[0] * o.0 - a[2] * o.1, o.1 - a[1] * o.0 - a[3] * o.1);
        out.push_str(&format!(
            "<g transform=\"matrix({} {} {} {} {} {})\">\n",
            fmt(a[0]),
            fmt(a[1]),
            fmt(a[2]),
            fmt(a[3]),
            fmt(e.0),
            fmt(e.1)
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

enum DrawItem<'a> {
    WireFill(&'a PlotWire),
    Hatch(&'a HatchModel),
    Image(&'a PlotImage),
    Wire(&'a PlotWire),
    Text(&'a PlotWire),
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

    let (first_wires, second_wires) = content
        .wires
        .split_at(content.group_splits.wires.min(content.wires.len()));
    let (first_hatches, second_hatches) = content
        .hatches
        .split_at(content.group_splits.hatches.min(content.hatches.len()));
    let (first_wipeouts, second_wipeouts) = content
        .wipeouts
        .split_at(content.group_splits.wipeouts.min(content.wipeouts.len()));
    let (first_images, second_images) = content
        .images
        .split_at(content.group_splits.images.min(content.images.len()));

    let mut plot_styles = ObjectPlotStyles::new(plot_style);
    let mut vp_clips: rustc_hash::FxHashMap<(usize, usize), String> =
        rustc_hash::FxHashMap::default();
    let mut gradients = 0;
    for (wires, hatches, wipeouts, images) in [
        (first_wires, first_hatches, first_wipeouts, first_images),
        (second_wires, second_hatches, second_wipeouts, second_images),
    ] {
        let mut items =
            Vec::with_capacity(wires.len() * 2 + hatches.len() + wipeouts.len() + images.len());
        let mut sequence = 0usize;
        let joined = crate::output::plot::join_bands(wires);
        for wire in joined.iter().map(|wire| &**wire) {
            if !wire.fill_tris.is_empty() {
                items.push((wire.draw_depth, 0u8, sequence, DrawItem::WireFill(wire)));
                sequence += 1;
            }
            items.push((wire.draw_depth, 2u8, sequence, DrawItem::Wire(wire)));
            sequence += 1;
            if !wire.searchable_text.is_empty()
                || (options.text_as_outlines && !wire.text_verts.is_empty())
            {
                items.push((wire.draw_depth, 3u8, sequence, DrawItem::Text(wire)));
                sequence += 1;
            }
        }
        for hatch in wipeouts.iter().chain(hatches.iter()) {
            items.push((hatch.draw_depth, 1u8, sequence, DrawItem::Hatch(hatch)));
            sequence += 1;
        }
        for image in images {
            items.push((
                image.image.draw_depth,
                1u8,
                sequence,
                DrawItem::Image(image),
            ));
            sequence += 1;
        }
        items.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        let mut open_layer: Option<&str> = None;
        for (_, _, _, item) in items {
            let layer = if options.layer_attributes {
                match &item {
                    DrawItem::WireFill(w) | DrawItem::Wire(w) | DrawItem::Text(w) => {
                        crate::output::plot::wire_layer(&w.wire, &content.entity_layers)
                    }
                    DrawItem::Hatch(h) => crate::output::plot::hatch_layer(h, &content.entity_layers),
                    DrawItem::Image(_) => None,
                }
            } else {
                None
            };
            let plot_style = match &item {
                DrawItem::WireFill(w) | DrawItem::Wire(w) | DrawItem::Text(w) => {
                    plot_styles.table(content.wire_plot_style(&w.wire))
                }
                DrawItem::Hatch(h) => plot_styles.table(content.hatch_plot_style(h)),
                DrawItem::Image(_) => None,
            };
            let vp_clip_ring = match &item {
                DrawItem::WireFill(w) | DrawItem::Wire(w) | DrawItem::Text(w) => {
                    w.plot_clip.as_deref()
                }
                _ => None,
            };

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
                    let clip_id = if let Some(id) = vp_clips.get(&key) {
                        id.clone()
                    } else {
                        let id = format!("vp-clip-{}", vp_clips.len());
                        let mut d = String::new();
                        let mut valid = true;
                        for (idx, &[x, y]) in ring.iter().enumerate() {
                            let (sx, sy) = map.apply(x + ox, y + oy);
                            if !sx.is_finite() || !sy.is_finite() {
                                valid = false;
                                break;
                            }
                            d.push_str(&format!(
                                "{} {} {} ",
                                if idx == 0 { 'M' } else { 'L' },
                                fmt(sx),
                                fmt(sy)
                            ));
                        }
                        if valid {
                            d.push('Z');
                            out.push_str(&format!(
                                "<clipPath id=\"{id}\"><path d=\"{d}\" clip-rule=\"evenodd\"/></clipPath>\n"
                            ));
                            vp_clips.insert(key, id.clone());
                            id
                        } else {
                            String::new()
                        }
                    };
                    if !clip_id.is_empty() {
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
    let [mut r, mut g, mut b, a] = wire.color;
    if a < 0.01 {
        return;
    }
    if matches!(
        wire.name.as_str(),
        "__paper_boundary__" | "paper_printable_area"
    ) {
        return;
    }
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
    [r, g, b] = screened_color([r, g, b], screening);

    let s = map.scale;
    let physical = if options.object_lineweights {
        lw_override_mm.unwrap_or(wire.line_weight_px as f64 * PX_TO_MM)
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
        let (mut areas, mut lines) = (String::new(), String::new());
        let dot = linetype_dot_mm(true, pen_mm as f32);
        for piece in crate::output::plot::taper_pieces(wire, view_h, s as f32, dot, window) {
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
        let color = hex_color([r, g, b]);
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
                hex_color([r, g, b]),
                fmt(width_mm.max(0.01)),
            ));
        }
        return;
    }
    // A wide polyline's band is geometry: square ends and mitred corners,
    // whatever pen the plot style gives lines, and it scales with the drawing.
    if band {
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
        if !d.is_empty() {
            out.push_str(&format!(
                "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"butt\" stroke-linejoin=\"miter\" stroke-miterlimit=\"10\"{opacity_attr}/>\n",
                d.trim_end(),
                hex_color([r, g, b]),
                fmt(width_mm.max(0.01)),
            ));
        }
        return;
    }

    // NaN separates sub-paths (pen-up), like the PDF `flush_line` pass.
    let mut d = String::new();
    let mut pen_down = false;
    let mut any = false;
    // A circle or arc is drawn as its curve, not as chords; a polyline's
    // pieces each start a path of their own.
    let spans = crate::output::plot::wire_arc_beziers(wire, view_h).unwrap_or_default();
    for (index, span) in spans.iter().enumerate() {
        let joined = index > 0 && spans[index - 1][3] == span[0];
        let [p0, c1, c2, p3] = span.map(|p| map.apply(p.x + ox, p.y + oy));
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
        any = true;
    }
    let chords = if spans.is_empty() { wire.points.as_slice() } else { &[] };
    for (pi, &[x, y, _]) in chords.iter().enumerate() {
        if x.is_nan() || y.is_nan() {
            pen_down = false;
            continue;
        }
        let p = wire.point_world(pi, view_h);
        let (sx, sy) = map.apply(p.x + ox, p.y + oy);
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
        any = true;
    }
    if !any {
        return;
    }
    out.push_str(&format!(
        "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\"{opacity_attr}{non_scaling}/>\n",
        d.trim_end(),
        hex_color([r, g, b]),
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
    for (ti, tri) in wire.fill_tris.chunks_exact(3).enumerate() {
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
    let (wox, woy) = (hatch.world_origin[0], hatch.world_origin[1]);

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
        let mut d = String::new();
        for [p, q] in segments {
            let (ax, ay) = map.apply(p[0] + ox, p[1] + oy);
            let (bx, by) = map.apply(q[0] + ox, q[1] + oy);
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

    // Arcs among the chords are written as curves (#3076).
    let mut d = String::new();
    let mut any = false;
    for ring in hatch.boundary.split(|p| p[0].is_nan() || p[1].is_nan()) {
        let points: Vec<glam::DVec2> = ring
            .iter()
            .map(|&[bx, by]| map.apply(bx as f64 + wox + ox, by as f64 + woy + oy))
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
            any = true;
        }
    }
    if !any {
        return;
    }
    let opacity = svg_opacity(a, options.transparency);
    let mut fill = hex_color([r, g, b]);
    if let Some(run) = gradient {
        let id = format!("gradient-{gradients}");
        *gradients += 1;
        let place = |[u, w]: [f64; 2]| {
            let [x, y] = run.frame.local(u, w);
            map.apply(x + wox + ox, y + woy + oy)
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

fn outline_path<'a>(paths: &'a mut Vec<(String, String)>, style: String) -> &'a mut String {
    if paths.last().is_none_or(|(current, _)| current != &style) {
        paths.push((style, String::new()));
    }
    &mut paths.last_mut().expect("just pushed").1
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

/// Re-emit the placed SDF quads as font-independent vector paths. Returns false
/// before emitting anything when any visible glyph or mapped point is unusable,
/// so the caller keeps the complete searchable `<text>` fallback.
fn emit_text_outlines(out: &mut String, wire: &WireModel, context: OutlineContext) -> bool {
    let verts = &wire.text_verts;
    if verts.is_empty() || verts.len() % 4 != 0 {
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
            let d = outline_path(&mut paths, style);
            for line in &halo.lines {
                for (index, &[x, y]) in line.iter().enumerate() {
                    let (x, y) = map_page.apply(x + context.ox, y + context.oy);
                    d.push_str(&format!("{} {} {} ", if index == 0 { 'M' } else { 'L' }, fmt(x), fmt(y)));
                }
            }
        }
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
                for triangle in glyph.fill_tris.chunks_exact(3) {
                    let points = triangle
                        .iter()
                        .map(|&point| page_point(glyph_point(point)))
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
            } else {
                let style = format!(
                    "fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"{}{}",
                    hex_color(color),
                    fmt(pen_of(glyph)),
                    opacity,
                    non_scaling_stroke_attr(options)
                );
                let d = outline_path(&mut paths, style);
                for stroke in &glyph.strokes {
                    if stroke.is_empty() {
                        continue;
                    }
                    for (index, &point) in stroke.iter().enumerate() {
                        let (x, y) = page_point(glyph_point(point));
                        d.push_str(&format!(
                            "{} {} {} ",
                            if index == 0 { 'M' } else { 'L' },
                            fmt(x),
                            fmt(y)
                        ));
                    }
                    if stroke.len() == 1 {
                        let (x, y) = page_point(glyph_point(stroke[0]));
                        d.push_str(&format!("L {} {} ", fmt(x), fmt(y)));
                    }
                }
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
        rgba.chunks_exact_mut(4).for_each(|px| px[3] = 255);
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
        .chunks_exact(3)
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
mod tests {
    use super::*;
    use crate::output::plot::PlotContent;
    use crate::scene::model::hatch_model::GradientKind;

    fn page_with(content: crate::output::plot::PlotContent, w: f64, h: f64) -> PlotPage {
        PlotPage {
            content,
            paper_w: w,
            paper_h: h,
            offset_x: 0.0,
            offset_y: 0.0,
            rotation_deg: 0,
            content_rotation: 0.0,
            scale: 1.0,
            clip: None,
            options: PlotOptions::default(),
            plot_style: None,
            geopdf: None,
            stamp: None,
        }
    }

    #[test]
    fn an_svg_export_removes_the_temporary_file_of_a_stopped_export() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("plan.svg");
        let stopped = crate::io::stopped_save_temp(&path);

        export_svg(&page_with(Default::default(), 210.0, 297.0), &path).unwrap();

        assert!(path.exists());
        assert!(!stopped.exists());
    }

    #[test]
    fn empty_page_builds_a_valid_svg_shell() {
        let page = page_with(Default::default(), 210.0, 297.0);
        let svg = build_svg(&page, None).expect("builds");
        assert!(svg.starts_with("<?xml"), "{svg}");
        assert!(svg.contains("viewBox=\"0 0 210 297\""), "{svg}");
        assert!(svg.contains("width=\"210mm\""), "{svg}");
        assert!(svg.contains("<rect"), "{svg}");
        assert!(svg.trim_end().ends_with("</svg>"), "{svg}");
    }

    #[test]
    fn svg_font_family_omits_resolved_shx_metadata() {
        let font =
            crate::scene::text::font_face::Face::with_code_page("cs_ENGINEERING.shx", "ANSI_1250");
        let paired = crate::scene::text::font_face::Face::with_big_font(&font, "chineset.shx");
        assert_eq!(svg_font_family(&font), "cs_ENGINEERING.shx, sans-serif");
        assert_eq!(svg_font_family(&paired), "cs_ENGINEERING.shx, sans-serif");
    }

    /// See-through objects keep their colour and carry the transparency once,
    /// as the element's opacity: a paler colour as well would fade them twice.
    #[test]
    fn transparency_is_the_opacity_and_not_a_paler_colour() {
        let wire = WireModel {
            color: [1.0, 0.0, 0.0, 0.4],
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0]].into(),
                extras: crate::scene::model::wire_model::WireExtras {
                    fill_tris: vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 20.0, 0.0]],
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let map = PageMap {
            paper_w: 100.0,
            paper_h: 100.0,
            scale: 1.0,
            rotation_deg: 0,
        };
        let options = PlotOptions {
            transparency: true,
            ..Default::default()
        };
        let mut line = String::new();
        emit_wire(&mut line, &wire, 0.0, 0.0, None, options, &map, None);
        assert!(line.contains("stroke=\"#ff0000\""), "{line}");
        assert_eq!(line.matches("opacity=\"0.4\"").count(), 1, "{line}");
        let mut fill = String::new();
        emit_wire_fills(&mut fill, &wire, 0.0, 0.0, None, options, &map);
        assert!(fill.contains("fill=\"#ff0000\""), "{fill}");
        assert_eq!(fill.matches("opacity=\"0.4\"").count(), 1, "{fill}");
    }

    #[test]
    fn a_wide_polyline_keeps_its_corners_and_its_taper() {
        let draw = |widths: Vec<f32>| {
            let gap = [f32::NAN; 3];
            let [a, b, c] = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]];
            let wire = WireModel {
                color: [1.0, 0.0, 0.0, 1.0],
                world_width: 2.0,
                geom: std::sync::Arc::new(crate::scene::WireGeom {
                    points: vec![a, b, gap, b, c, gap, c, a].into(),
                    extras: crate::scene::model::wire_model::WireExtras {
                        taper_widths: widths,
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let map = PageMap {
                paper_w: 100.0,
                paper_h: 100.0,
                scale: 1.0,
                rotation_deg: 0,
            };
            let mut out = String::new();
            emit_wire(&mut out, &wire, 0.0, 0.0, None, PlotOptions::default(), &map, None);
            out
        };
        // One closed path with mitred corners and square ends.
        let band = draw(Vec::new());
        assert_eq!(band.matches("M ").count(), 1, "{band}");
        assert!(band.contains("Z\""), "{band}");
        assert!(band.contains("stroke-linejoin=\"miter\""), "{band}");
        assert!(band.contains("stroke-linecap=\"butt\""), "{band}");
        // Each tapered segment is a filled area, not a stroke of one width.
        let taper = draw(vec![0.0, 2.0, 0.0, 2.0, 2.0, 0.0, 2.0, 0.0]);
        assert_eq!(taper.matches("Z").count(), 3, "{taper}");
        assert!(taper.contains("stroke=\"none\""), "{taper}");
    }

    #[test]
    fn y_flip_puts_bottom_left_geometry_at_the_svg_bottom() {
        // A wire point at paper y=0 (sheet bottom) must land at y=paper_h in SVG.
        let map = PageMap {
            paper_w: 210.0,
            paper_h: 297.0,
            scale: 1.0,
            rotation_deg: 0,
        };
        assert_eq!(map.apply(10.0, 0.0), (10.0, 297.0));
        assert_eq!(map.apply(0.0, 297.0), (0.0, 0.0));
    }

    #[test]
    fn wires_land_in_data_layer_groups_when_the_option_is_on() {
        let content = PlotContent {
            wires: std::sync::Arc::new(vec![PlotWire {
                wire: WireModel::solid(
                    "126".to_string(),
                    vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
                    [1.0, 0.0, 0.0, 1.0],
                    false,
                ),
                draw_depth: 0.5,
            }]),
            entity_layers: std::collections::HashMap::from([(
                crate::scene::Scene::handle_from_wire_name("126").expect("handle parses"),
                "Parcels".to_string(),
            )]),
            ..Default::default()
        };

        // Default: no layer groups, output unchanged.
        let mut page = page_with(Default::default(), 210.0, 297.0);
        page.content = content;
        let svg = build_svg(&page, None).expect("builds");
        assert!(
            !svg.contains("data-layer"),
            "default output must carry no layer markup: {svg}"
        );

        // Opt-in: every drawn item sits in its drawing-layer group.
        page.options = PlotOptions {
            layer_attributes: true,
            pdf_layers: true,
            ..Default::default()
        };
        let svg = build_svg(&page, None).expect("builds");
        assert!(
            svg.contains("<g data-layer=\"Parcels\">"),
            "the wire must sit in its layer group: {svg}"
        );
    }

    #[test]
    fn data_layer_groups_escape_the_layer_name() {
        let content = PlotContent {
            wires: std::sync::Arc::new(vec![PlotWire {
                wire: WireModel::solid(
                    "127".to_string(),
                    vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
                    [1.0, 0.0, 0.0, 1.0],
                    false,
                ),
                draw_depth: 0.5,
            }]),
            entity_layers: std::collections::HashMap::from([(
                crate::scene::Scene::handle_from_wire_name("127").expect("handle parses"),
                "a\"b<&c".to_string(),
            )]),
            ..Default::default()
        };
        let mut page = page_with(Default::default(), 210.0, 297.0);
        page.content = content;
        page.options = PlotOptions {
            layer_attributes: true,
            pdf_layers: true,
            ..Default::default()
        };
        let svg = build_svg(&page, None).expect("builds");
        assert!(
            svg.contains("<g data-layer=\"a&quot;b&lt;&amp;c\">"),
            "attribute escaping: {svg}"
        );
    }

    #[test]
    fn per_occurrence_layers_override_a_shared_insert_handle() {
        let wire = |layer: &str, depth| {
            let mut wire = WireModel::solid(
                "126".to_string(),
                vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
                [1.0, 0.0, 0.0, 1.0],
                false,
            );
            wire.set_effective_layer(Some(std::sync::Arc::from(layer)));
            PlotWire {
                wire,
                draw_depth: depth,
            }
        };
        let content = PlotContent {
            wires: std::sync::Arc::new(vec![wire("FIRST", 0.4), wire("SECOND", 0.5)]),
            entity_layers: std::collections::HashMap::from([(
                crate::scene::Scene::handle_from_wire_name("126").expect("handle parses"),
                "OUTER_INSERT".to_string(),
            )]),
            ..Default::default()
        };
        let mut page = page_with(content, 210.0, 297.0);
        page.options = PlotOptions {
            layer_attributes: true,
            pdf_layers: true,
            ..Default::default()
        };
        let svg = build_svg(&page, None).expect("builds");
        assert!(svg.contains("<g data-layer=\"FIRST\">"), "{svg}");
        assert!(svg.contains("<g data-layer=\"SECOND\">"), "{svg}");
        assert!(!svg.contains("data-layer=\"OUTER_INSERT\""), "{svg}");
    }

    #[test]
    fn hatches_land_in_layer_groups_through_their_plotted_entity() {
        // Hatch models name their fill pattern in `name` — `SOLID`, `ANSI31`,
        // … — which parses to nothing. The layer attribution must come from
        // the entity the model plots for instead.
        let mut tagged = HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: None,
            render_instance: None,
            world_origin: [0.0, 0.0],
            boundary: std::sync::Arc::new(vec![[20.0, 20.0], [40.0, 20.0], [40.0, 40.0]]),
            boundary_wcs: None,
            fill_plane: None,
            fill_plane_boundary: None,
            boundary_exterior: None,
            boundary_sources: None,
            boundary_paths: None,
            style: document::entities::HatchStyleType::Normal,
            pattern: HatchPattern::Solid,
            name: "SOLID".into(),
            color: [1.0, 1.0, 0.0, 1.0],
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            draw_depth: 0.3,
        };
        let content_for = |hatch: HatchModel| crate::output::plot::PlotContent {
            hatches: vec![hatch],
            entity_layers: std::collections::HashMap::from([(
                crate::scene::Scene::handle_from_wire_name("128").expect("handle parses"),
                "Parcels".to_string(),
            )]),
            ..Default::default()
        };
        let mut page = page_with(Default::default(), 210.0, 297.0);
        page.options = PlotOptions {
            layer_attributes: true,
            pdf_layers: true,
            ..Default::default()
        };

        // A hatch whose entity is unknown carries no layer markup.
        page.content = content_for(tagged.clone());
        let svg = build_svg(&page, None).expect("builds");
        assert!(
            !svg.contains("data-layer=\"Parcels\""),
            "no entity set: {svg}"
        );

        // With the plotted entity recorded, the fill sits in its layer group.
        tagged.entity = Some(crate::scene::Scene::handle_from_wire_name("128").expect("handle"));
        page.content = content_for(tagged.clone());
        let svg = build_svg(&page, None).expect("builds");
        assert!(
            svg.contains("<g data-layer=\"Parcels\">"),
            "the hatch fill must sit in its layer group: {svg}"
        );

        tagged.effective_layer = Some(std::sync::Arc::from("INHERITED_PLACEMENT"));
        page.content = content_for(tagged);
        let svg = build_svg(&page, None).expect("builds");
        assert!(
            svg.contains("<g data-layer=\"INHERITED_PLACEMENT\">"),
            "placement metadata must beat the raw entity fallback: {svg}"
        );
        assert!(!svg.contains("data-layer=\"Parcels\""), "{svg}");
    }

    /// A page of 60 × 50 mm with a gradient from red to white over a square at
    /// 30°, for colour 1.
    fn gradient_page(kind: GradientKind, invert: bool) -> PlotPage {
        let hatch = HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: None,
            render_instance: None,
            world_origin: [10.0, 10.0],
            boundary: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]].into(),
            boundary_wcs: None,
            fill_plane: None,
            fill_plane_boundary: None,
            boundary_exterior: None,
            boundary_sources: None,
            boundary_paths: None,
            style: document::entities::HatchStyleType::Normal,
            pattern: HatchPattern::Gradient {
                angle_deg: 30.0,
                color2: [1.0; 4],
                kind,
                invert,
                shift: 0.4,
                frame: None,
            },
            name: "GRADIENT".into(),
            color: [1.0, 0.0, 0.0, 1.0],
            aci: 1,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            draw_depth: 0.3,
        };
        page_with(PlotContent { hatches: vec![hatch], ..Default::default() }, 60.0, 50.0)
    }

    /// Every gradient shape is drawn between its own two colours, as on the
    /// screen: its white stays white and a colour-dependent table leaves it
    /// alone. The page is turned and scaled, which the shades follow.
    #[test]
    fn a_gradient_is_drawn_in_its_shades() {
        const PIXELS_PER_MM: f64 = 10.0;
        let mut table = PlotStyleTable::identity("Grey.ctb");
        table.aci_entries[1].color = Some([90; 3]);
        for (kind, invert) in GradientKind::CHOICES {
            let mut page = gradient_page(kind, invert);
            page.rotation_deg = 90;
            page.scale = 1.5;
            let svg = build_svg(&page, Some(&table)).expect("builds");
            let native = svg.matches("Gradient id=").count();
            assert_eq!(native, usize::from(kind != GradientKind::Curved), "{svg}");

            let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).expect("reads");
            let mut picture = resvg::tiny_skia::Pixmap::new(600, 500).unwrap();
            let fit = 600.0 / tree.size().width();
            let to_pixels = resvg::tiny_skia::Transform::from_scale(fit, fit);
            resvg::render(&tree, to_pixels, &mut picture.as_mut());

            let map = PageMap { paper_w: 60.0, paper_h: 50.0, scale: 1.5, rotation_deg: 90 };
            let frame = page.content.hatches[0].gradient_box(30.0).unwrap();
            for (x, y) in (0..81).map(|k| (1.0 + 2.25 * (k % 9) as f64, 1.0 + 2.25 * (k / 9) as f64)) {
                let [u, w] = frame.along([x, y]);
                let light = (frame.mix(kind, invert, 0.4, u, w) * 255.0) as i32;
                let (px, py) = map.apply(x + 10.0, y + 10.0);
                let at = |mm: f64| (mm * PIXELS_PER_MM) as u32;
                let shown = picture.pixel(at(px), at(py)).unwrap();
                let (r, g, b) = (shown.red(), shown.green(), shown.blue());
                assert!(
                    r == 255 && g == b && (g as i32 - light).abs() <= 5,
                    "{kind:?} {invert} at ({x}, {y}): {:?}, not {light}",
                    [r, g, b]
                );
            }
        }
    }

    /// Two gradients of a page have their own names, a see-through one carries
    /// the transparency once, and a named plot style with a colour paints the
    /// whole fill in it.
    #[test]
    fn gradients_keep_their_names_transparency_and_plot_style() {
        for (kind, uses) in [(GradientKind::Linear, "fill"), (GradientKind::Curved, "clip-path")] {
            let mut page = gradient_page(kind, false);
            page.content.hatches[0].color[3] = 0.4;
            page.content.hatches.push(page.content.hatches[0].clone());
            page.options.transparency = true;
            let svg = build_svg(&page, None).expect("builds");
            for name in ["gradient-0", "gradient-1"] {
                assert_eq!(svg.matches(&format!("id=\"{name}\"")).count(), 1, "{svg}");
                assert_eq!(svg.matches(&format!("{uses}=\"url(#{name})\"")).count(), 1, "{svg}");
            }
            assert_eq!(svg.matches("opacity=\"0.4\"").count(), 2, "{svg}");

            let mut table = PlotStyleTable::identity("Grey.stb");
            table.is_stb = true;
            let mut normal = table.aci_entries[1].clone();
            normal.color = Some([90; 3]);
            table.named_entries.insert("Normal".to_string(), normal);
            let svg = build_svg(&page, Some(&table)).expect("builds");
            assert!(svg.contains("fill=\"#5a5a5a\"") && !svg.contains("gradient-"), "{svg}");
        }
    }

    #[test]
    fn non_scaling_stroke_is_opt_in_and_only_marks_stroked_paths() {
        use crate::scene::model::hatch_model::PatFamily;

        let line = WireModel::solid(
            "L1".to_string(),
            vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
            [1.0, 0.0, 0.0, 1.0],
            false,
        );
        let mut fill = WireModel::default();
        fill.color = [0.0, 0.0, 1.0, 1.0];
        fill.fill_tris = vec![[5.0, 5.0, 0.0], [10.0, 5.0, 0.0], [5.0, 10.0, 0.0]];
        let wires = std::sync::Arc::new(vec![
            PlotWire {
                wire: line,
                draw_depth: 0.5,
            },
            PlotWire {
                wire: fill,
                draw_depth: 0.4,
            },
        ]);
        let hatch = |pattern, color| HatchModel {
            entity: None,
            effective_layer: None,
            pattern_origin: None,
            render_instance: None,
            world_origin: [0.0, 0.0],
            boundary: std::sync::Arc::new(vec![
                [20.0, 20.0],
                [40.0, 20.0],
                [40.0, 40.0],
                [20.0, 40.0],
            ]),
            boundary_wcs: None,
            fill_plane: None,
            fill_plane_boundary: None,
            boundary_exterior: None,
            boundary_sources: None,
            boundary_paths: None,
            style: document::entities::HatchStyleType::Normal,
            pattern,
            name: "GENERATED".into(),
            color,
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            draw_depth: 0.3,
        };
        let hatches = vec![
            hatch(
                HatchPattern::Pattern(vec![PatFamily {
                    angle_deg: 0.0,
                    x0: 0.0,
                    y0: 0.0,
                    dx: 0.0,
                    dy: 5.0,
                    dashes: Vec::new(),
                }]),
                [0.0, 1.0, 0.0, 1.0],
            ),
            hatch(HatchPattern::Solid, [1.0, 1.0, 0.0, 1.0]),
        ];
        let render = |enabled| {
            let content = crate::output::plot::PlotContent {
                wires: wires.clone(),
                hatches: hatches.clone(),
                ..Default::default()
            };
            let mut page = page_with(content, 210.0, 297.0);
            page.options.non_scaling_stroke = enabled;
            build_svg(&page, None).expect("SVG")
        };
        assert!(!render(false).contains("vector-effect"));
        let svg = render(true);
        let stroked = svg
            .lines()
            .find(|line| line.contains("stroke=\"#ff0000\""))
            .expect("stroked line");
        assert!(stroked.contains("vector-effect=\"non-scaling-stroke\""));
        let filled = svg
            .lines()
            .find(|line| line.contains("fill=\"#0000ff\""))
            .expect("filled triangle");
        assert!(!filled.contains("vector-effect"));
        let pattern = svg
            .lines()
            .find(|line| line.contains("stroke=\"#00ff00\""))
            .expect("pattern-hatch stroke");
        assert!(pattern.contains("vector-effect=\"non-scaling-stroke\""));
        let solid_hatch = svg
            .lines()
            .find(|line| line.contains("fill=\"#ffff00\""))
            .expect("solid hatch fill");
        assert!(!solid_hatch.contains("vector-effect"));
        assert_eq!(svg.matches("vector-effect=").count(), 2);
        roxmltree::Document::parse(&svg).expect("well-formed SVG");

        let pdf = |enabled| {
            let content = crate::output::plot::PlotContent {
                wires: wires.clone(),
                hatches: hatches.clone(),
                ..Default::default()
            };
            let mut page = page_with(content, 210.0, 297.0);
            page.options.non_scaling_stroke = enabled;
            crate::output::pdf_export::render_pdf_bytes(&[page], None).expect("PDF")
        };
        // Raw bytes and the stream-text trailer carry a per-render document ID;
        // the decoded content stream is the deterministic part and must not
        // react to this SVG-only flag.
        let stream_text = |bytes: &[u8]| {
            let text = crate::output::pdf_export::pdf_stream_text(bytes);
            text.rsplit_once("%%EOF")
                .map(|(_, content)| content.to_string())
                .unwrap_or(text)
        };
        assert_eq!(
            stream_text(&pdf(false)),
            stream_text(&pdf(true)),
            "the SVG-only flag changed the PDF content stream"
        );
    }

    #[test]
    fn rotation_matches_the_pdf_ctm_convention() {
        // PDF 90°: x' = paper_w - s*y, y' = s*x, then SVG flips y.
        let map = PageMap {
            paper_w: 297.0,
            paper_h: 210.0,
            scale: 1.0,
            rotation_deg: 90,
        };
        let (x, y) = map.apply(0.0, 0.0);
        assert_eq!((x, y), (297.0, 210.0));
        let (x, y) = map.apply(5.0, 7.0);
        assert_eq!((x, y), (297.0 - 7.0, 210.0 - 5.0));
        let map = PageMap {
            paper_w: 210.0,
            paper_h: 297.0,
            scale: 1.0,
            rotation_deg: 180,
        };
        let (x, y) = map.apply(0.0, 0.0);
        assert_eq!((x, y), (210.0, 0.0));
    }

    #[test]
    fn wire_points_become_a_stroked_path() {
        let wire = WireModel::solid(
            "L1".to_string(),
            vec![[10.0, 20.0, 0.0], [30.0, 40.0, 0.0]],
            [1.0, 0.0, 0.0, 1.0],
            false,
        );
        let content = crate::output::plot::PlotContent {
            wires: std::sync::Arc::new(vec![PlotWire {
                wire,
                draw_depth: 0.5,
            }]),
            ..Default::default()
        };
        let svg = build_svg(&page_with(content, 210.0, 297.0), None).expect("builds");
        // y=20 → 277, y=40 → 257 after the flip.
        assert!(svg.contains("M 10 277 L 30 257"), "{svg}");
        assert!(svg.contains("stroke=\"#ff0000\""), "{svg}");
    }

    #[test]
    fn a_dashed_line_ends_on_dashes_like_on_the_screen() {
        let mut wire = WireModel::solid(
            "L1".to_string(),
            vec![[10.0, 20.0, 0.0], [120.0, 20.0, 0.0]],
            [1.0, 0.0, 0.0, 1.0],
            false,
        );
        let mut pattern = [0.0; 8];
        pattern[0] = 20.0;
        pattern[1] = -20.0;
        wire.set_dash_pattern(40.0, pattern);
        let content = crate::output::plot::PlotContent {
            wires: std::sync::Arc::new(vec![PlotWire {
                wire,
                draw_depth: 0.5,
            }]),
            ..Default::default()
        };
        let svg = build_svg(&page_with(content, 210.0, 297.0), None).expect("builds");
        // 110 units hold 25 + gap + 20 + gap + 25.
        assert!(
            svg.contains("M 10 277 L 35 277 M 55 277 L 75 277 M 95 277 L 120 277"),
            "{svg}"
        );
        assert!(!svg.contains("stroke-dasharray"), "{svg}");
    }

    /// A drawing in metres at 1:20. The dots were a point long in the units of
    /// the drawing, and the dashes shrank to make room for them.
    #[test]
    fn the_dots_of_a_linetype_are_points_on_paper_at_any_scale() {
        let mut wire = WireModel::solid(
            "L1".to_string(),
            vec![[0.0, 1.0, 0.0], [2.5, 1.0, 0.0]],
            [1.0, 0.0, 0.0, 1.0],
            false,
        );
        wire.set_dash_pattern(1.0, [0.5, -0.25, 0.0, -0.25, 0.0, 0.0, 0.0, 0.0]);
        let content = crate::output::plot::PlotContent {
            wires: std::sync::Arc::new(vec![PlotWire {
                wire,
                draw_depth: 0.5,
            }]),
            ..Default::default()
        };
        let mut page = page_with(content, 210.0, 297.0);
        page.scale = 50.0;
        let svg = build_svg(&page, None).expect("builds");
        // On paper 25 - 12.5 - dot - 12.5, with a whole dash at each end.
        assert!(
            svg.contains(
                "M 0 247 L 25 247 M 37.475 247 L 37.525 247 M 50 247 L 75 247 \
                 M 87.475 247 L 87.525 247 M 100 247 L 125 247"
            ),
            "{svg}"
        );
    }

    /// A line of a million units through the sheet, dashed 20 with gaps of 5.
    #[test]
    fn only_the_part_of_a_long_line_on_the_sheet_is_cut_into_dashes() {
        let mut wire = WireModel::solid(
            "L1".to_string(),
            vec![[-1_000_000.0, 100.0, 0.0], [1_000_000.0, 100.0, 0.0]],
            [1.0, 0.0, 0.0, 1.0],
            false,
        );
        wire.set_dash_pattern(25.0, [20.0, -5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let content = crate::output::plot::PlotContent {
            wires: std::sync::Arc::new(vec![PlotWire {
                wire,
                draw_depth: 0.5,
            }]),
            ..Default::default()
        };
        let svg = build_svg(&page_with(content, 210.0, 297.0), None).expect("builds");
        let path = svg
            .lines()
            .find(|line| line.contains("stroke=\"#ff0000\""))
            .expect("the line");
        // The sheet is 210 wide, with a margin on each side.
        let dashes = path.matches("M ").count();
        assert!((9..=13).contains(&dashes), "{dashes} dashes: {path}");
        assert_eq!(path.matches(" L ").count(), dashes, "{path}");
    }

    #[test]
    fn nan_splits_subpaths_and_helpers_stay_paper_coloured() {
        let wire = WireModel::solid(
            "L1".to_string(),
            vec![
                [0.0, 0.0, 0.0],
                [f32::NAN, f32::NAN, 0.0],
                [5.0, 5.0, 0.0],
                [6.0, 5.0, 0.0],
            ],
            [0.0, 0.0, 1.0, 1.0],
            false,
        );
        let content = crate::output::plot::PlotContent {
            wires: std::sync::Arc::new(vec![PlotWire {
                wire,
                draw_depth: 0.5,
            }]),
            ..Default::default()
        };
        let svg = build_svg(&page_with(content, 100.0, 100.0), None).expect("builds");
        assert!(svg.contains("M 0 100"), "{svg}");
        assert!(svg.contains("M 5 95 L 6 95"), "{svg}");
        // Screen helpers never plot.
        let helper = WireModel::solid(
            "__paper_boundary__".to_string(),
            vec![[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
            [0.0, 0.0, 0.0, 1.0],
            false,
        );
        let content = crate::output::plot::PlotContent {
            wires: std::sync::Arc::new(vec![PlotWire {
                wire: helper,
                draw_depth: 0.5,
            }]),
            ..Default::default()
        };
        let svg = build_svg(&page_with(content, 100.0, 100.0), None).expect("builds");
        assert!(!svg.contains("<path d=\"M"), "{svg}");
    }

    #[test]
    fn colour_number_and_escape_helpers() {
        assert_eq!(xml_escape("a&b<c>\"d\""), "a&amp;b&lt;c&gt;&quot;d&quot;");
        assert_eq!(hex_color([1.0, 0.0, 0.0]), "#ff0000");
        assert_eq!(fmt(10.0), "10");
        assert_eq!(fmt(2.5004), "2.5");
        assert_eq!(fmt(0.0001), "0");
    }

    #[test]
    fn mtext_canvas_mask_is_white_on_paper_but_explicit_fill_keeps_its_color() {
        for (flags, expected_fill) in [(0x03, "#ffffff"), (0x01, "#ff0000")] {
            let mut text = document::entities::MText::with_value(
                "MASK",
                document::types::Vector3::new(10.0, 10.0, 0.0),
            );
            text.height = 2.5;
            text.background_fill_flags = flags;
            text.background_color = document::types::Color::Index(1);
            let wires = crate::scene::convert::tessellate::tessellate(
                &document::Document::new(),
                document::Handle::new(123),
                &document::EntityType::MText(Box::new(text)),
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
            let fills = wires
                .into_iter()
                .filter(|wire| wire.points.is_empty() && !wire.fill_tris.is_empty())
                .map(|wire| PlotWire {
                    wire,
                    draw_depth: 0.5,
                })
                .collect::<Vec<_>>();
            assert_eq!(fills.len(), 1, "flags={flags:#x}");
            let content = crate::output::plot::PlotContent {
                wires: std::sync::Arc::new(fills),
                ..Default::default()
            };
            let svg = build_svg(&page_with(content, 210.0, 297.0), None).expect("builds");
            assert!(
                svg.lines().any(|line| {
                    line.starts_with("<path") && line.contains(&format!("fill=\"{expected_fill}\""))
                }),
                "flags={flags:#x}: wrong mask color in {svg}"
            );
        }
    }
    #[test]
    fn text_as_outlines_replaces_font_dependent_text_with_vector_paths() {
        // Other tests share and can reset the global atlas. Rebuild the quads
        // whenever that happens, as the existing PDF export regressions do.
        let mut text = String::new();
        let mut outlined = String::new();
        let mut fallback = String::new();
        let mut stable = false;
        for _ in 0..8 {
            let generation = crate::scene::text::sdf_atlas::generation();
            let mtext = document::entities::MText::with_value(
                "AB",
                document::types::Vector3::new(10.0, 10.0, 0.0),
            );
            let wires = crate::scene::convert::tessellate::tessellate(
                &document::Document::new(),
                document::Handle::new(124),
                &document::EntityType::MText(Box::new(mtext)),
                false,
                [1.0; 4],
                0.0,
                [0.0; 8],
                1.0,
                1.0,
                None,
                None,
                [1.0; 4],
                false,
                Default::default(),
            );
            assert!(wires.iter().any(|wire| !wire.text_verts.is_empty()));
            let wires = wires
                .into_iter()
                .map(|wire| PlotWire {
                    wire,
                    draw_depth: 0.5,
                })
                .collect::<Vec<_>>();
            let render = |outlines| {
                let content = crate::output::plot::PlotContent {
                    wires: std::sync::Arc::new(wires.clone()),
                    ..Default::default()
                };
                let mut page = page_with(content, 210.0, 297.0);
                page.options.text_as_outlines = outlines;
                page.options.stamp = true;
                build_svg(&page, None).expect("builds")
            };
            text = render(false);
            outlined = render(true);

            // A stale/unknown atlas key must not drop the label or emit a
            // partial outline run: retain the original searchable text.
            let mut fallback_wires = wires.clone();
            for vertex in fallback_wires
                .iter_mut()
                .flat_map(|wire| wire.wire.text_verts.iter_mut())
            {
                vertex.uv = [-1.0, -1.0];
            }
            let content = crate::output::plot::PlotContent {
                wires: std::sync::Arc::new(fallback_wires),
                ..Default::default()
            };
            let mut page = page_with(content, 210.0, 297.0);
            page.options.text_as_outlines = true;
            fallback = build_svg(&page, None).expect("fallback builds");
            if crate::scene::text::sdf_atlas::generation() == generation {
                stable = true;
                break;
            }
        }
        assert!(stable, "glyph atlas did not stabilize after eight attempts");

        assert!(text.contains("<text"), "default mode must keep text runs");
        assert!(
            text.contains("Open CAD Studio |"),
            "the default plot stamp remains searchable"
        );
        assert!(
            !outlined.contains("<text") && !outlined.contains("font-family"),
            "outline mode must not need a viewer font: {outlined}"
        );
        assert!(
            outlined.lines().any(|line| line.starts_with("<path")),
            "outline mode emitted no vector glyphs: {outlined}"
        );
        roxmltree::Document::parse(&outlined).expect("outline SVG is well-formed XML");
        assert!(fallback.contains(">AB</text>"), "{fallback}");
    }
    #[test]
    fn text_outlines_preserve_inline_colors_rotation_and_decoration_placement() {
        use crate::scene::text::sdf_atlas::{self, GlyphAtlas};

        // A local atlas keeps this geometry assertion independent of other
        // tests resetting the process-global atlas used by the full builder.
        let mut atlas = GlyphAtlas::new(512, 512);
        let mut wire = WireModel::default();
        for (text, origin, color) in [
            ("R", [40.0, 50.0, 0.0], [1.0, 0.0, 0.0, 1.0]),
            (r"\LG\l", [45.0, 50.0, 0.0], [0.0, 1.0, 0.0, 1.0]),
        ] {
            let (quads, _) = crate::scene::text::glyph_quads::layout_glyph_quads(
                &mut atlas,
                2.5,
                std::f32::consts::FRAC_PI_6,
                1.0,
                0.0,
                1.0,
                "txt",
                false,
                text,
            );
            crate::scene::pipeline::text_gpu::push_glyph_vertices(
                &mut wire.text_verts,
                &quads,
                origin,
                1.0,
                color,
                0.0,
            );
        }
        let glyphs = GlyphSnapshot {
            table: atlas.export_table(),
            solid_key: sdf_atlas::uv_key(atlas.solid_uv()),
        };
        let vertex_xy = |vertex: &crate::scene::pipeline::text_gpu::TextVertex| {
            [
                vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
                vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
            ]
        };
        let decoration = wire
            .text_verts
            .chunks_exact(4)
            .find(|quad| sdf_atlas::uv_key([quad[3].uv[0], quad[3].uv[1]]) == glyphs.solid_key)
            .expect("generated underline quad");
        let corners = [0, 1, 2, 3].map(|index| vertex_xy(&decoration[index]));
        let map = PageMap {
            paper_w: 210.0,
            paper_h: 297.0,
            scale: 1.0,
            rotation_deg: 0,
        };
        let points = corners.map(|point| map.apply(point[0], point[1]));
        let expected_decoration = format!(
            "M {} {} L {} {} L {} {} L {} {} Z",
            fmt(points[0].0),
            fmt(points[0].1),
            fmt(points[1].0),
            fmt(points[1].1),
            fmt(points[2].0),
            fmt(points[2].1),
            fmt(points[3].0),
            fmt(points[3].1),
        );

        let emit = |wire: &WireModel, glyphs: &GlyphSnapshot| {
            let mut out = String::new();
            let emitted = emit_text_outlines(
                &mut out,
                wire,
                OutlineContext {
                    ox: 0.0,
                    oy: 0.0,
                    plot_style: None,
                    options: PlotOptions {
                        text_as_outlines: true,
                        ..Default::default()
                    },
                    map: &map,
                    glyphs,
                },
            );
            (emitted, out)
        };
        let (emitted, paths) = emit(&wire, &glyphs);
        assert!(emitted);
        assert!(!paths.contains("<text") && !paths.contains("font-family"));
        assert!(paths.contains("#ff0000"), "red run missing: {paths}");
        assert!(paths.contains("#00ff00"), "green run missing: {paths}");
        assert!(
            paths.contains(&expected_decoration),
            "rotated underline moved: expected {expected_decoration} in {paths}"
        );
        // The strokes take the pen of the object, not one of the glyph's size.
        let mut heavy = wire.clone();
        heavy.line_weight_px = 3.0;
        let (_, heavy) = emit(&heavy, &glyphs);
        let pens: Vec<f64> = heavy
            .split("stroke-width=\"")
            .skip(1)
            .map(|rest| rest.split('"').next().unwrap().parse().unwrap())
            .collect();
        assert!(!pens.is_empty(), "{heavy}");
        assert!(
            pens.iter().all(|pen| (pen - 3.0 * PX_TO_MM).abs() < 1e-3),
            "{pens:?}"
        );
        let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\">{paths}</svg>");
        roxmltree::Document::parse(&svg).expect("well-formed outline SVG");

        // The second quad is malformed after a valid first quad. Nothing from
        // the valid prefix may escape before the whole-wire fallback decision.
        let mut malformed = wire.clone();
        malformed.text_verts[4].pos[0] = f32::NAN;
        let (emitted, partial) = emit(&malformed, &glyphs);
        assert!(!emitted && partial.is_empty(), "partial label: {partial}");

        let first_key = sdf_atlas::uv_key([wire.text_verts[3].uv[0], wire.text_verts[3].uv[1]]);
        let mut degenerate = GlyphSnapshot {
            table: glyphs.table.clone(),
            solid_key: glyphs.solid_key,
        };
        let glyph = degenerate.table.get_mut(&first_key).expect("first glyph");
        glyph.plane_max = glyph.plane_min;
        let (emitted, partial) = emit(&wire, &degenerate);
        assert!(!emitted && partial.is_empty(), "partial label: {partial}");

        let mut nonfinite_alpha = wire.clone();
        nonfinite_alpha.text_verts[4].color[3] = f32::NAN;
        nonfinite_alpha.text_verts[7].uv = [-1.0, -1.0];
        let (emitted, partial) = emit(&nonfinite_alpha, &glyphs);
        assert!(!emitted && partial.is_empty(), "partial label: {partial}");

        // Empty substrokes are ignored and a one-point stroke becomes a
        // zero-length segment, painted as a dot by the inherited round cap.
        let mut point_wire = WireModel::default();
        point_wire.text_verts = wire.text_verts[..4].to_vec();
        let mut point_glyphs = GlyphSnapshot {
            table: glyphs.table.clone(),
            solid_key: glyphs.solid_key,
        };
        let glyph = point_glyphs.table.get_mut(&first_key).expect("point glyph");
        let point = glyph.plane_min;
        glyph.fill_tris.clear();
        glyph.strokes = vec![Vec::new(), vec![point]];
        let (emitted, point_path) = emit(&point_wire, &point_glyphs);
        let origin = vertex_xy(&point_wire.text_verts[0]);
        let (x, y) = map.apply(origin[0], origin[1]);
        let expected_dot = format!("M {} {} L {} {}", fmt(x), fmt(y), fmt(x), fmt(y));
        assert!(
            emitted && point_path.contains(&expected_dot),
            "{point_path}"
        );
    }
    /// With the atlas keeping its UVs across growth (tiles persist), one
    /// snapshot taken after the stamp's layout serves the page text and the
    /// stamp alike: the drawing quads laid out before the growth still
    /// resolve, and there is no pre-stamp snapshot to keep.
    #[test]
    fn stamp_atlas_growth_keeps_one_post_stamp_snapshot_valid() {
        use crate::scene::text::glyph_quads::layout_glyph_quads;
        use crate::scene::text::sdf_atlas::{self, GlyphAtlas};

        let mut atlas = GlyphAtlas::new(64, 64);
        let (drawing_quads, _) =
            layout_glyph_quads(&mut atlas, 2.5, 0.0, 1.0, 0.0, 1.0, "txt", false, "A");
        let mut drawing = WireModel::default();
        crate::scene::pipeline::text_gpu::push_glyph_vertices(
            &mut drawing.text_verts,
            &drawing_quads,
            [20.0, 20.0, 0.0],
            1.0,
            [0.0, 0.0, 0.0, 1.0],
            0.0,
        );
        let drawing_key =
            sdf_atlas::uv_key([drawing.text_verts[3].uv[0], drawing.text_verts[3].uv[1]]);

        let height_before_stamp = atlas.height();
        let label = crate::output::plot_stamp::StampSetup::default().label(&Default::default());
        let (stamp_quads, _) =
            layout_glyph_quads(&mut atlas, 2.5, 0.0, 1.0, 0.0, 1.0, "txt", false, &label);
        let mut stamp = WireModel::default();
        crate::scene::pipeline::text_gpu::push_glyph_vertices(
            &mut stamp.text_verts,
            &stamp_quads,
            [4.0, 3.0, 0.0],
            1.0,
            [0.25, 0.25, 0.25, 1.0],
            0.0,
        );
        assert!(
            atlas.height() > height_before_stamp,
            "the generated stamp must force this small atlas to grow"
        );
        // The single post-stamp snapshot is all the export keeps.
        let glyphs = GlyphSnapshot::from_atlas(&atlas);
        assert!(
            glyphs.table.contains_key(&drawing_key),
            "growth keeps UVs, so the one post-stamp snapshot still serves the page"
        );
        let map = PageMap {
            paper_w: 210.0,
            paper_h: 297.0,
            scale: 1.0,
            rotation_deg: 0,
        };
        let emit = |wire: &WireModel, glyphs: &GlyphSnapshot| {
            let mut out = String::new();
            let emitted = emit_text_outlines(
                &mut out,
                wire,
                OutlineContext {
                    ox: 0.0,
                    oy: 0.0,
                    plot_style: None,
                    options: PlotOptions {
                        text_as_outlines: true,
                        ..Default::default()
                    },
                    map: &map,
                    glyphs,
                },
            );
            (emitted, out)
        };
        let (emitted, page_paths) = emit(&drawing, &glyphs);
        assert!(emitted && !page_paths.is_empty(), "page text: {page_paths}");
        let (emitted, stamp_paths) = emit(&stamp, &glyphs);
        assert!(
            emitted && !stamp_paths.is_empty(),
            "stamp text: {stamp_paths}"
        );
    }

    #[test]
    fn xml_escape_replaces_every_codepoint_forbidden_by_xml_10() {
        assert_eq!(
            xml_escape("A\u{0}\u{2}\u{b}\u{c}\u{1f}B"),
            "A\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}B"
        );
        assert_eq!(xml_escape("\u{fffe}\u{ffff}"), "\u{fffd}\u{fffd}");
        assert_eq!(xml_escape("tab\tline\ncarriage\r"), "tab\tline\ncarriage\r");
        assert_eq!(
            xml_escape("C1:\u{80}; Unicode:č😀"),
            "C1:\u{80}; Unicode:č😀"
        );
        assert_eq!(
            xml_attr("a\u{0}b\u{7}\"'<>&"),
            "a\u{fffd}b\u{fffd}&quot;&apos;&lt;&gt;&amp;"
        );
    }

    #[test]
    fn forbidden_xml_control_in_text_does_not_invalidate_the_document() {
        let mut wire = WireModel::default();
        wire.searchable_text = vec![crate::scene::model::wire_model::SearchableTextRun {
            text: "before\u{2}after".to_string(),
            origin: [10.0, 20.0, 0.0],
            height: 2.0,
            rotation: 0.0,
            color: [0.0, 0.0, 0.0, 1.0],
            bold: false,
            font: "Arial".to_string(),
            adv_width: 10.0,
            ..Default::default()
        }];
        let content = crate::output::plot::PlotContent {
            wires: std::sync::Arc::new(vec![PlotWire {
                wire,
                draw_depth: 0.5,
            }]),
            ..Default::default()
        };
        let svg = build_svg(&page_with(content, 210.0, 297.0), None).expect("builds");
        assert!(svg.contains("before\u{fffd}after"), "{svg}");
        roxmltree::Document::parse(&svg).expect("the exported SVG is well-formed XML");
    }

    /// A `<text>` stands on its run: its width whatever the font, turned with
    /// the page, leaning or mirrored through a matrix about its origin.
    #[test]
    fn text_takes_the_width_turn_lean_and_mirroring_of_its_run() {
        let drawn = |rotation: f32, shear: f32, mirrored: bool, page_turn: i32| {
            let mut wire = WireModel::default();
            wire.searchable_text = vec![crate::scene::model::wire_model::SearchableTextRun {
                text: "TEST 123".to_string(),
                origin: [10.0, 20.0, 0.0],
                height: 5.0,
                adv_width: 14.0,
                rotation,
                shear,
                mirrored,
                color: [0.0, 0.0, 0.0, 1.0],
                font: "Arial".to_string(),
                ..Default::default()
            }];
            let map = PageMap { paper_w: 100.0, paper_h: 100.0, scale: 1.0, rotation_deg: page_turn };
            let mut out = String::new();
            emit_searchable_text(&mut out, &wire, 0.0, 0.0, None, PlotOptions::default(), &map);
            out
        };
        let level = drawn(0.0, 0.0, false, 0);
        assert!(level.contains("textLength=\"14\" lengthAdjust=\"spacingAndGlyphs\""), "{level}");
        assert!(!level.contains("transform"), "{level}");
        let turned = drawn(0.0, 0.0, false, 90);
        assert!(turned.contains("rotate(-90 80 90)"), "{turned}");
        let leaning = drawn(0.0, 0.5, false, 0);
        assert!(leaning.contains("translate(10 80) matrix(1 0 -0.5 1 0 0) translate(-10 -80)"), "{leaning}");
        let mirrored = drawn(std::f32::consts::PI, 0.0, true, 0);
        assert!(mirrored.contains("matrix(-1 0 0 1 0 0)"), "{mirrored}");
    }

    #[test]
    fn clip_rect_becomes_a_clip_path() {
        let mut page = page_with(Default::default(), 210.0, 297.0);
        page.clip = Some((10.0, 20.0, 100.0, 50.0));
        let svg = build_svg(&page, None).expect("builds");
        assert!(svg.contains("<clipPath id=\"plot-clip\">"), "{svg}");
        // y-flipped: rect y = 297 - (20 + 50) = 227.
        assert!(
            svg.contains("x=\"10\" y=\"227\" width=\"100\" height=\"50\""),
            "{svg}"
        );
    }

    /// A red picture of 40 by 40 at 10,10 of the sheet.
    fn picture() -> PlotImage {
        let image = crate::scene::model::image_model::ImageModel::from_rgba_rect(
            [200, 0, 0, 255].repeat(4),
            2,
            2,
            [10.0, 10.0, 50.0, 50.0],
        );
        PlotImage {
            image: image.expect("a picture"),
            clips: Vec::new(),
            raster_fade: 0,
            region_adjustments: None,
            underlay_page: None,
        }
    }

    fn drawn(picture: PlotImage) -> String {
        let content = crate::output::plot::PlotContent {
            images: vec![picture],
            ..Default::default()
        };
        let svg = build_svg(&page_with(content, 100.0, 100.0), None).expect("builds");
        roxmltree::Document::parse(&svg).expect("valid SVG XML");
        svg
    }

    /// The fade of a picture shows in a plot without transparency too.
    #[test]
    fn a_faded_picture_is_drawn_pale() {
        assert!(!drawn(picture()).contains("opacity"));
        let mut faded = picture();
        faded.raster_fade = 40;
        let svg = drawn(faded);
        assert!(svg.contains(" opacity=\"0.6\""), "{svg}");
    }

    /// Outlines that cut a picture leave what is inside all of them: SVG shows
    /// what is inside any shape of one clip path, so each has a clip path and
    /// they go one in the other.
    #[test]
    fn a_picture_is_cut_by_each_of_its_outlines() {
        let mut picture = picture();
        let square = |low: f64, high: f64| vec![[low, low], [high, low], [high, high], [low, high]];
        picture.clips = vec![square(5.0, 30.0), square(20.0, 90.0)];
        let svg = drawn(picture);
        assert_eq!(svg.matches("<clipPath id=\"img-clip-").count(), 2, "{svg}");
        let document = roxmltree::Document::parse(&svg).unwrap();
        let image = document
            .descendants()
            .find(|node| node.has_tag_name("image"))
            .expect("the picture");
        let cuts = image.ancestors().filter(|node| {
            node.attribute("clip-path")
                .is_some_and(|clip| clip.starts_with("url(#img-clip-"))
        });
        assert_eq!(cuts.count(), 2, "{svg}");
        // The outline of a block with a part cut out crosses itself.
        for path in document.descendants().filter(|node| {
            node.has_tag_name("path")
                && node
                    .parent_element()
                    .and_then(|parent| parent.attribute("id"))
                    .is_some_and(|id| id.starts_with("img-clip-"))
        }) {
            assert_eq!(path.attribute("clip-rule"), Some("evenodd"), "{svg}");
        }
    }

    /// A picture with a clip of its own shows the part of it that its triangles
    /// cover; a whole one needs no cut.
    #[test]
    fn a_picture_keeps_the_clip_of_its_own() {
        assert!(!drawn(picture()).contains("img-clip"), "a whole picture");
        let mut half = picture();
        half.image.verts.truncate(3);
        let svg = drawn(half);
        // y-flipped: the triangle 10,10 50,10 50,50 of the sheet.
        assert!(svg.contains("M 10 90 L 50 90 L 50 50 Z"), "{svg}");
        assert!(svg.contains("<g clip-path=\"url(#img-clip-"), "{svg}");
    }

    /// A face of a shaded view keeps the tones of its light, whatever a plot style makes of
    /// the colour of its object.
    #[test]
    fn a_plot_style_leaves_the_faces_of_a_shaded_view_alone() {
        let mut black = PlotStyleTable::identity("black.ctb");
        black.aci_entries[5].color = Some([0; 3]);
        let drawn = |of_a_view: bool| {
            let mut face = WireModel::default();
            face.color = [0.2, 0.4, 0.8, 1.0];
            face.fill_tris = vec![[10.0, 10.0, 0.0], [50.0, 10.0, 0.0], [50.0, 50.0, 0.0]];
            (face.aci, face.fill_is_3d) = (5, of_a_view);
            let content = crate::output::plot::PlotContent {
                wires: std::sync::Arc::new(vec![PlotWire { wire: face, draw_depth: 0.0 }]),
                ..Default::default()
            };
            build_svg(&page_with(content, 100.0, 100.0), Some(&black)).expect("builds")
        };
        let (face, fill) = (drawn(true), drawn(false));
        assert!(face.to_lowercase().contains("#3366cc"), "{face}");
        assert!(!fill.to_lowercase().contains("#3366cc"), "{fill}");
    }

    #[test]
    fn wire_plot_clip_emits_evenodd_clip_path() {
        let mut wire = WireModel::default();
        wire.points = vec![[0.0, 0.0, 0.0], [100.0, 100.0, 0.0]].into();
        wire.color = [0.0, 0.0, 0.0, 1.0];
        wire.plot_clip = Some(std::sync::Arc::from(
            [[10.0, 10.0], [90.0, 10.0], [50.0, 90.0]].as_slice(),
        ));
        let content = crate::output::plot::PlotContent {
            wires: std::sync::Arc::new(vec![PlotWire {
                wire,
                draw_depth: 0.5,
            }]),
            ..Default::default()
        };
        let svg = build_svg(&page_with(content, 100.0, 100.0), None).expect("builds");
        assert!(svg.contains("<clipPath id=\"vp-clip-0\">"), "{svg}");
        assert!(svg.contains("clip-rule=\"evenodd\""), "{svg}");
        assert!(svg.contains("<g clip-path=\"url(#vp-clip-0)\">"), "{svg}");
        roxmltree::Document::parse(&svg).expect("valid SVG XML");
    }
}
