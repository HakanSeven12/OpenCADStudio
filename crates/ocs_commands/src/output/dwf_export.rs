// DWF export — plots the shared paper-space `PlotPage` model to a DWF 6
// package: a zip after a "(DWF V06.00)" tag holding a manifest and, for each
// sheet, a descriptor and a W2D graphics stream. It is the package the DWF
// underlay reader (`scene::model::underlay_vector::dwf`) opens, written the
// other way round.
//
// Scope of this first version:
// - Wires (curves flattened, dashes cut as on screen), lineweights, colours
//   through the plot style, solid fills, hatches, wipeouts, text, raster
//   images and the plot stamp.
// - Graphics units are 1/1200 inch on paper, y up, origin at the sheet's
//   lower left. The stream's `Units` carry the plot scale, so a reader maps
//   the sheet back to the units it was plotted from.
// - Everything is cut to the sheet (and to the plot window, when the page
//   has one): the stream itself clips nothing.

use std::io::Write as _;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::output::pdf_export::{index_to_paper, linetype_dot_mm, object_to_paper};
use crate::output::draw_order::{DrawGroup, DrawItem};
use crate::output::plot::{GradientRun, PlotImage, PlotOptions, PlotPage, PlotQuality};
use crate::io::plot_style::{ObjectPlotStyles, PlotStyleTable, PlotStyleTableExt};
use crate::output::plot_stamp::PlotStamp;
use crate::output::svg_export::screened_color;
use crate::scene::model::hatch_model::{HatchModel, HatchPattern};
use crate::scene::model::underlay_vector::CAP_PER_EM;
use crate::scene::model::wire_model::SearchableTextRun;
use crate::scene::text::glyph_to_world::{self, GlyphSnapshot, QuadBasis};
use crate::scene::text::sdf_atlas::{self, GlyphExport};
use crate::scene::WireModel;

/// Graphics units to a millimetre of paper: each is 1/1200 inch.
const UNITS_PER_MM: f64 = 1200.0 / 25.4;
/// Screen pixels (96 dpi) to millimetres.
const PX_TO_MM: f64 = 25.4 / 96.0;
/// Points to millimetres: the thinnest pen is a tenth of a point.
const PT_TO_MM: f64 = 25.4 / 72.0;
/// The most points one polyline or triangle strip of the stream counts: a
/// byte, or a zero byte and sixteen bits more for the counts past 255.
const MAX_COUNT: usize = 255 + 1 + u16::MAX as usize;
/// How far a flattened curve may leave its curve, in graphics units.
const CURVE_TOLERANCE: f64 = 0.5;
/// The package tag every DWF 6 file starts with, before its zip.
const PACKAGE_TAG: &[u8] = b"(DWF V06.00)";
/// The format's own identifiers for a plotted sheet: its section type and
/// the interface a package of such sheets declares.
const EPLOT_SECTION: &str = "com.autodesk.dwf.ePlot";
const EPLOT_INTERFACE_ID: &str = "715941D4-1AC2-4545-8185-BC40E053B551";
const EPLOT_INTERFACE_HREF: &str = "http://www.autodesk.com/viewers";

/// One sheet of the package: a plot page under the name readers list it by.
pub struct DwfSheet<'a> {
    pub name: &'a str,
    pub page: &'a PlotPage,
}

/// The plot stamp of a page and, when the page asks for text as outlines, the
/// stamp laid out as glyph quads.
struct Stamp {
    text: PlotStamp,
    outline: Option<WireModel>,
}

/// The bytes of a DWF 6 package with one section per sheet, in order.
pub fn build_dwf(
    sheets: &[DwfSheet<'_>],
    fallback_plot_style: Option<&PlotStyleTable>,
) -> Result<Vec<u8>, String> {
    // The stamps are laid out first, so that the one snapshot of the atlas
    // knows their glyphs too.
    let stamps: Vec<Option<Stamp>> = sheets
        .iter()
        .map(|sheet| {
            let text = sheet.page.plot_stamp()?;
            let outline = sheet.page.options.text_as_outlines.then(|| text.wire());
            Some(Stamp { text, outline })
        })
        .collect();
    let outlined = stamps.iter().flatten().any(|stamp| stamp.outline.is_some());
    let laid_out = sheets
        .iter()
        .flat_map(|sheet| sheet.page.content.wires.iter())
        .any(|wire| !wire.wire.text_verts.is_empty());
    let glyphs = (outlined || laid_out)
        .then(|| sdf_atlas::text_atlas().lock().ok())
        .flatten()
        .map(|atlas| GlyphSnapshot::from_atlas(&atlas));
    build_dwf_with_glyphs(sheets, fallback_plot_style, glyphs.as_ref(), &stamps)
}

/// [`build_dwf`] with the glyphs of the atlas the pages' text was laid out
/// on, and the stamp of the pages that ask for one.
fn build_dwf_with_glyphs(
    sheets: &[DwfSheet<'_>],
    fallback_plot_style: Option<&PlotStyleTable>,
    glyphs: Option<&GlyphSnapshot>,
    stamps: &[Option<Stamp>],
) -> Result<Vec<u8>, String> {
    if sheets.is_empty() {
        return Err("Nothing to export: no sheet was given.".to_string());
    }
    let unit_mm = 1.0 / UNITS_PER_MM;
    let mut manifest_sections = String::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (index, sheet) in sheets.iter().enumerate() {
        let page = sheet.page;
        let stream = page_stream(page, fallback_plot_style, glyphs, stamps.get(index).and_then(Option::as_ref))?;
        let section_id = object_id(&stream, index, 0);
        let stream_id = object_id(&stream, index, 1);
        let section = format!("{EPLOT_SECTION}_{section_id}");
        let stream_href = format!("{section}\\{stream_id}.w2d");
        let descriptor_href = format!("{section}\\descriptor.xml");
        let (paper_w, paper_h) = (page.paper_w.max(1.0), page.paper_h.max(1.0));
        let descriptor = format!(
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
                "<ePlot:Page xmlns:ePlot=\"DWF-ePlot:1.2\" version=\"1.2\" name=\"{name}\" ",
                "plotOrder=\"{order}\" color=\"128 128 128\">",
                "<ePlot:Paper units=\"mm\" width=\"{w}\" height=\"{h}\" color=\"255 255 255\" ",
                "clip=\"0 0 {w} {h}\"/>",
                "<ePlot:Resources>",
                "<ePlot:GraphicResource role=\"2d streaming graphics\" mime=\"application/x-w2d\" ",
                "href=\"{href}\" size=\"{size}\" objectId=\"{id}\" ",
                "transform=\"{unit} 0 0 0 0 {unit} 0 0 0 0 1 0 0 0 0 1\"/>",
                "</ePlot:Resources></ePlot:Page>\n",
            ),
            name = xml_attr(sheet.name),
            order = index + 1,
            w = number(paper_w),
            h = number(paper_h),
            href = xml_attr(&stream_href),
            size = stream.len(),
            id = stream_id,
            unit = unit_mm,
        );
        manifest_sections.push_str(&format!(
            concat!(
                "<dwf:Section type=\"{kind}\" name=\"{section}\" title=\"{title}\"><dwf:Toc>",
                "<dwf:Resource role=\"2d streaming graphics\" mime=\"application/x-w2d\" ",
                "href=\"{stream}\"/>",
                "<dwf:Resource role=\"descriptor\" mime=\"text/xml\" href=\"{descriptor}\"/>",
                "</dwf:Toc></dwf:Section>",
            ),
            kind = EPLOT_SECTION,
            section = xml_attr(&section),
            title = xml_attr(sheet.name),
            stream = xml_attr(&stream_href),
            descriptor = xml_attr(&descriptor_href),
        ));
        files.push((descriptor_href.replace('\\', "/"), descriptor.into_bytes()));
        files.push((stream_href.replace('\\', "/"), stream));
    }
    let manifest_id = object_id(manifest_sections.as_bytes(), sheets.len(), 2);
    let manifest = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
            "<dwf:Manifest xmlns:dwf=\"DWF-Manifest:6.0\" version=\"6.0\" objectId=\"{id}\">",
            "<dwf:Interfaces><dwf:Interface objectId=\"{interface}\" name=\"ePlot\" ",
            "href=\"{href}\"/></dwf:Interfaces>",
            "<dwf:Properties>",
            "<dwf:Property name=\"SourceProductName\" value=\"Open CAD Studio\"/>",
            "<dwf:Property name=\"SourceProductVersion\" value=\"{version}\"/>",
            "</dwf:Properties>",
            "<dwf:Sections>{sections}</dwf:Sections></dwf:Manifest>\n",
        ),
        id = manifest_id,
        interface = EPLOT_INTERFACE_ID,
        href = EPLOT_INTERFACE_HREF,
        version = xml_attr(crate::APP_VERSION),
        sections = manifest_sections,
    );

    // The zip follows the tag in one file, its offsets counted from the
    // start of the file: the writer begins after the tag.
    let mut cursor = std::io::Cursor::new(PACKAGE_TAG.to_vec());
    cursor.set_position(PACKAGE_TAG.len() as u64);
    let mut zip = zip::ZipWriter::new(cursor);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let failed = |error: &dyn std::fmt::Display| format!("Failed to build DWF package: {error}");
    for (name, data) in
        std::iter::once(("manifest.xml".to_string(), manifest.into_bytes())).chain(files)
    {
        zip.start_file(name, options).map_err(|e| failed(&e))?;
        zip.write_all(&data).map_err(|e| failed(&e))?;
    }
    Ok(zip.finish().map_err(|e| failed(&e))?.into_inner())
}

/// Export several sheets into one DWF file.
#[cfg(not(target_arch = "wasm32"))]
pub fn export_dwf_pages(
    sheets: &[DwfSheet<'_>],
    path: &Path,
    fallback_plot_style: Option<&PlotStyleTable>,
) -> Result<(), String> {
    let bytes = build_dwf(sheets, fallback_plot_style)?;
    let temp_path = crate::io::save_temp_path(path);
    if let Err(error) = std::fs::write(&temp_path, bytes) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(format!("Failed to write DWF data: {error}"));
    }
    if let Err(error) = crate::io::replace_save_file(&temp_path, path, false) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(format!("Failed to replace DWF file: {error}"));
    }
    crate::io::remove_stale_save_temps(path);
    Ok(())
}

/// Export one page to a DWF file, as the sheet `name`.
#[cfg(not(target_arch = "wasm32"))]
pub fn export_dwf(page: &PlotPage, name: &str, path: &Path) -> Result<(), String> {
    export_dwf_pages(&[DwfSheet { name, page }], path, None)
}

#[cfg(target_arch = "wasm32")]
pub fn export_dwf(_page: &PlotPage, _name: &str, _path: &Path) -> Result<(), String> {
    Err("DWF export is not available in the web version.".into())
}

#[cfg(target_arch = "wasm32")]
pub fn export_dwf_pages(
    _sheets: &[DwfSheet<'_>],
    _path: &Path,
    _fallback_plot_style: Option<&PlotStyleTable>,
) -> Result<(), String> {
    Err("DWF export is not available in the web version.".into())
}

/// An identifier in the format's `8-4-4-4-12` shape, fixed by what it names
/// so the same sheets always build the same package.
fn object_id(data: &[u8], index: usize, role: u8) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.update((index as u64).to_le_bytes());
    hasher.update([role]);
    let hash = hasher.finalize();
    let hex: String = hash[..16].iter().map(|b| format!("{b:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// A number as short as it reads back exactly: no exponent, no trailing zeros.
fn number(value: f64) -> String {
    let text = format!("{value:.9}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-" || text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

fn xml_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Controls an XML 1.0 document cannot carry.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

// ── The page on the sheet ───────────────────────────────────────────────────

/// Plot coordinates to graphics units: the plot scale and the page's quarter
/// turns, as the PDF and SVG backends place them, with y up.
struct PageMap {
    paper_w: f64,
    paper_h: f64,
    scale: f64,
    rotation_deg: i32,
}

impl PageMap {
    fn apply(&self, x: f64, y: f64) -> [f64; 2] {
        let s = self.scale;
        let (xt, yt) = match self.rotation_deg {
            90 => (self.paper_w - s * y, s * x),
            180 => (self.paper_w - s * x, self.paper_h - s * y),
            270 => (s * y, self.paper_h - s * x),
            _ => (s * x, s * y),
        };
        [xt * UNITS_PER_MM, yt * UNITS_PER_MM]
    }
}

/// The sheet's graphics stream.
fn page_stream(
    page: &PlotPage,
    fallback_plot_style: Option<&PlotStyleTable>,
    glyphs: Option<&GlyphSnapshot>,
    stamp: Option<&Stamp>,
) -> Result<Vec<u8>, String> {
    let paper_w = page.paper_w.max(1.0);
    let paper_h = page.paper_h.max(1.0);
    let map = PageMap {
        paper_w,
        paper_h,
        scale: page.scale.max(1e-6) as f64,
        rotation_deg: page.rotation_deg,
    };
    let plot_style = page.plot_style.as_ref().or(fallback_plot_style);
    let (w, h) = (
        (paper_w * UNITS_PER_MM).round() as i32,
        (paper_h * UNITS_PER_MM).round() as i32,
    );
    // What is drawn: the sheet, narrowed to the plot window when there is
    // one. Half a unit of slack keeps what lies on an edge.
    let mut bounds = [
        -0.49,
        -0.49,
        paper_w * UNITS_PER_MM + 0.49,
        paper_h * UNITS_PER_MM + 0.49,
    ];
    let sheet = bounds;
    if let Some((cx, cy, cw, ch)) = page.clip {
        let corners = [
            map.apply(cx as f64, cy as f64),
            map.apply((cx + cw) as f64, cy as f64),
            map.apply((cx + cw) as f64, (cy + ch) as f64),
            map.apply(cx as f64, (cy + ch) as f64),
        ];
        let low = |axis: usize| {
            corners
                .iter()
                .map(|p| p[axis])
                .fold(f64::INFINITY, f64::min)
        };
        let high = |axis: usize| {
            corners
                .iter()
                .map(|p| p[axis])
                .fold(f64::NEG_INFINITY, f64::max)
        };
        let window = [low(0), low(1), high(0), high(1)];
        if window.iter().all(|v| v.is_finite()) && window[0] < window[2] && window[1] < window[3] {
            bounds = [
                bounds[0].max(window[0]),
                bounds[1].max(window[1]),
                bounds[2].min(window[2]),
                bounds[3].min(window[3]),
            ];
        }
    }

    let units_per_drawing_unit = UNITS_PER_MM * map.scale;
    let step = number(units_per_drawing_unit);
    let units = format!("(({step} 0 0 0)(0 {step} 0 0)(0 0 1 0)(0 0 0 1))");
    let unit_mm = number(1.0 / UNITS_PER_MM);
    let mut stream = Stream::new();
    stream.extended("W2D V06.00");
    stream.extended(&format!(
        "Creator 'Open CAD Studio {}'",
        crate::APP_VERSION
    ));
    stream.extended(&format!("Units '' {units}"));
    stream.extended(&format!("View 0,0 {w},{h}"));
    stream.extended(&format!(
        "PlotInfo show 0 mm {pw} {ph} 0 0 {pw} {ph} (({unit_mm} 0 0)(0 {unit_mm} 0)(0 0 1))",
        pw = number(paper_w),
        ph = number(paper_h),
    ));
    stream.out.push(b'V');
    stream.extended(&format!(
        "Viewport '' (Contour 1 4 {w},0 {w},{h} 0,{h} 0,0) (Units '' {units})"
    ));
    if bounds[0] < bounds[2] && bounds[1] < bounds[3] {
        emit_page_content(&mut stream, page, plot_style, glyphs, &map, bounds)?;
    }
    if let Some(stamp) = stamp {
        // The stamp lies on the paper, outside the plot's scale, turn and
        // window.
        let paper = PageMap {
            paper_w,
            paper_h,
            scale: 1.0,
            rotation_deg: 0,
        };
        let context = Context {
            offset: (0.0, 0.0),
            plot_style: None,
            glyphs,
            options: page.options,
            map: &paper,
            bounds: sheet,
            window: None,
        };
        emit_stamp(&mut stream, stamp, &context);
    }
    stream.extended("EndOfDWF");
    Ok(stream.out)
}

/// The page's content, item by item.
fn emit_page_content(
    stream: &mut Stream,
    page: &PlotPage,
    plot_style: Option<&PlotStyleTable>,
    glyphs: Option<&GlyphSnapshot>,
    map: &PageMap,
    bounds: [f64; 4],
) -> Result<(), String> {
    let content = &page.content;
    let offset = (page.offset_x, page.offset_y);
    let options = page.options;
    let mut plot_styles = ObjectPlotStyles::new(plot_style);
    let window = page.drawn_window();
    for group in DrawGroup::of(content) {
        let joined = group.joined_wires();
        for item in group.items(&joined, true) {
            let plot_style = item.plot_style(content, &mut plot_styles);
            let context = Context {
                offset,
                plot_style,
                glyphs,
                options,
                map,
                bounds,
                window,
            };
            match item {
                DrawItem::WireFill(wire) => emit_wire_fills(stream, &wire.wire, &context),
                DrawItem::Hatch(hatch) => emit_hatch(stream, hatch, &context),
                DrawItem::Image(image) => emit_image(stream, image, &context)?,
                DrawItem::Wire(wire) => emit_wire(stream, &wire.wire, &context),
                DrawItem::Text(wire) => emit_text(stream, &wire.wire, &context),
            }
        }
    }
    Ok(())
}

struct Context<'a> {
    offset: (f64, f64),
    plot_style: Option<&'a PlotStyleTable>,
    /// The atlas the page's text was laid out on, when it could be read.
    glyphs: Option<&'a GlyphSnapshot>,
    options: PlotOptions,
    map: &'a PageMap,
    bounds: [f64; 4],
    /// What the page shows of the drawing.
    window: Option<[f64; 4]>,
}

impl Context<'_> {
    /// A plot coordinate on the sheet, in graphics units.
    fn place(&self, x: f64, y: f64) -> [f64; 2] {
        self.map.apply(x + self.offset.0, y + self.offset.1)
    }

    /// A pen width in graphics units, at least one.
    fn pen(&self, width_mm: f64) -> i32 {
        (width_mm * UNITS_PER_MM)
            .round()
            .clamp(1.0, i32::MAX as f64) as i32
    }

    /// The width a lineweight plots at, in millimetres: the plot style's
    /// when it sets one, as the other backends resolve it.
    fn lineweight_mm(&self, style_mm: Option<f64>, line_weight_px: f32) -> f64 {
        let physical = if self.options.object_lineweights {
            style_mm.unwrap_or(line_weight_px as f64 * PX_TO_MM)
        } else {
            0.1 * PT_TO_MM
        }
        .max(0.1 * PT_TO_MM);
        if self.options.scale_lineweights {
            physical * self.map.scale
        } else {
            physical
        }
    }
}

/// The colour screened towards white. A DWF colour holds no transparency, so
/// a plot that keeps it blends the colour with the paper.
fn plotted_color(rgb: [f32; 3], alpha: f32, screening: f32, options: PlotOptions) -> [f32; 3] {
    let shown = if options.transparency { alpha.clamp(0.0, 1.0) } else { 1.0 };
    screened_color(rgb, screening.clamp(0.0, 1.0) * shown)
}

fn rgb_bytes([r, g, b]: [f32; 3]) -> [u8; 3] {
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [channel(r), channel(g), channel(b)]
}

// ── Wires ───────────────────────────────────────────────────────────────────

fn emit_wire(stream: &mut Stream, wire: &WireModel, context: &Context) {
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
    let mut style_mm: Option<f64> = None;
    let mut screening = 1.0;
    let mut color_overridden = false;
    if let Some(table) = context.plot_style {
        if wire.aci > 0 || table.is_stb {
            if let Some(color) = table.resolve_style_color(wire.aci) {
                [r, g, b] = color;
                color_overridden = true;
            }
            style_mm = table.resolve_style_lineweight(wire.aci).map(|mm| mm as f64);
            screening = table.resolve_style_screening(wire.aci);
        }
    }
    if !color_overridden {
        [r, g, b] = object_to_paper(wire.aci, [r, g, b]);
    }
    let color = rgb_bytes(plotted_color([r, g, b], a, screening, context.options));
    let scale = context.map.scale;
    let width_mm = if wire.world_width > 0.0 {
        wire.world_width as f64 * scale
    } else {
        context.lineweight_mm(style_mm, wire.line_weight_px)
    };
    let pen = context.pen(width_mm);
    let view_h = context.map.paper_h / scale;

    // A tapered band fills the area each segment covers; a segment without
    // width is a plain line at the pen weight.
    if wire.world_width > 0.0 && !wire.taper_widths.is_empty() {
        let place = |p: glam::DVec2| context.place(p.x, p.y);
        let dot = linetype_dot_mm(true, wire.line_weight_px * PX_TO_MM as f32);
        let window = context.window;
        for piece in crate::output::plot::taper_pieces(wire, view_h, scale as f32, dot, window) {
            match piece {
                crate::output::plot::TaperPiece::Quad(quad) => {
                    fill_polygon(stream, color, &quad.map(place), context.bounds);
                }
                crate::output::plot::TaperPiece::Line(a, b) => {
                    for piece in clip_polyline(&[place(a), place(b)], context.bounds) {
                        let points = rounded(&piece);
                        if points.len() >= 2 {
                            stream.color(color);
                            stream.weight(context.pen(context.lineweight_mm(style_mm, wire.line_weight_px)));
                            stream.polyline(&points);
                        }
                    }
                }
            }
        }
        return;
    }

    // A dashed wire is cut into its dashes as the screen lays them out.
    let mut runs: Vec<Vec<[f64; 2]>> = Vec::new();
    let dot = linetype_dot_mm(wire.world_width > 0.0, wire.line_weight_px * PX_TO_MM as f32);
    if let Some(dashes) = crate::output::plot::dash_runs(wire, view_h, scale as f32, dot, context.window) {
        runs.extend(
            dashes
                .iter()
                .map(|run| run.iter().map(|p| context.place(p.x, p.y)).collect()),
        );
    } else if wire.world_width > 0.0 {
        // The segments of a band that meet are one run, back to its start when
        // the band is closed.
        for path in crate::output::plot::band_paths(wire, view_h) {
            let place = |p: glam::DVec2| context.place(p.x, p.y);
            let mut at = place(path.start);
            let mut run = vec![at];
            for (controls, end) in path.steps {
                let end = place(end);
                match controls {
                    Some([c1, c2]) => flatten_cubic(&mut run, at, place(c1), place(c2), end),
                    None => run.push(end),
                }
                at = end;
            }
            if path.closed && run.last() != run.first() {
                run.push(run[0]);
            }
            runs.push(run);
        }
    } else if let Some(spans) = crate::output::plot::wire_arc_beziers(wire, view_h) {
        // A circle or arc is drawn along its curve, not along the screen's
        // chords.
        let mut run: Vec<[f64; 2]> = Vec::new();
        let mut last = None;
        for span in spans {
            // A polyline's pieces each start a run of their own.
            if last.is_some_and(|end| end != span[0]) {
                runs.push(std::mem::take(&mut run));
            }
            last = Some(span[3]);
            let [p0, c1, c2, p3] = span.map(|p| context.place(p.x, p.y));
            if run.is_empty() {
                run.push(p0);
            }
            flatten_cubic(&mut run, p0, c1, c2, p3);
        }
        runs.push(run);
    } else {
        let mut run: Vec<[f64; 2]> = Vec::new();
        for (index, &[x, y, _]) in wire.points.iter().enumerate() {
            if x.is_nan() || y.is_nan() {
                runs.push(std::mem::take(&mut run));
                continue;
            }
            let p = wire.point_world(index, view_h);
            run.push(context.place(p.x, p.y));
        }
        runs.push(run);
    }

    let mut styled = false;
    for run in runs {
        for piece in clip_polyline(&run, context.bounds) {
            let points = rounded(&piece);
            if points.len() < 2 {
                continue;
            }
            if !styled {
                stream.color(color);
                stream.weight(pen);
                styled = true;
            }
            stream.polyline(&points);
        }
    }
}

/// The points of a cubic after its start, close enough to it that the
/// polyline through them never leaves the curve by more than the tolerance.
fn flatten_cubic(out: &mut Vec<[f64; 2]>, p0: [f64; 2], c1: [f64; 2], c2: [f64; 2], p3: [f64; 2]) {
    let second = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        ((a[0] - 2.0 * b[0] + c[0]).powi(2) + (a[1] - 2.0 * b[1] + c[1]).powi(2)).sqrt()
    };
    let bend = second(p0, c1, c2).max(second(c1, c2, p3));
    let pieces = if bend.is_finite() {
        ((0.75 * bend / CURVE_TOLERANCE).sqrt().ceil() as usize).clamp(1, 1024)
    } else {
        1
    };
    for step in 1..=pieces {
        let t = step as f64 / pieces as f64;
        let u = 1.0 - t;
        let weight = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        out.push([
            weight[0] * p0[0] + weight[1] * c1[0] + weight[2] * c2[0] + weight[3] * p3[0],
            weight[0] * p0[1] + weight[1] * c1[1] + weight[2] * c2[1] + weight[3] * p3[1],
        ]);
    }
}

/// Solid triangle fills (SOLID fills, arrowheads, 2-D overlays).
fn emit_wire_fills(stream: &mut Stream, wire: &WireModel, context: &Context) {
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
    } else if wire.fill_is_3d {
        // A face of a shaded view keeps the tones of its light.
        [r, g, b] = plotted_color([r, g, b], a, 1.0, context.options);
    } else {
        let mut screening = 1.0;
        let mut color_overridden = false;
        if let Some(table) = context.plot_style {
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
        [r, g, b] = plotted_color([r, g, b], a, screening, context.options);
    }
    let color = rgb_bytes([r, g, b]);
    for (index, triangle) in wire.fill_tris.as_chunks::<3>().0.iter().enumerate() {
        let corner = |k: usize| {
            let [x, y, _] = triangle[k];
            let low = wire
                .fill_tris_low
                .get(index * 3 + k)
                .copied()
                .unwrap_or([0.0; 3]);
            context.place(x as f64 + low[0] as f64, y as f64 + low[1] as f64)
        };
        fill_polygon(
            stream,
            color,
            &[corner(0), corner(1), corner(2)],
            context.bounds,
        );
    }
}

// ── Hatches and wipeouts ────────────────────────────────────────────────────

fn emit_hatch(stream: &mut Stream, hatch: &HatchModel, context: &Context) {
    if hatch.boundary.is_empty() {
        return;
    }
    let is_wipeout = hatch.name == "WIPEOUT_FILL";
    let [mut r, mut g, mut b, a] = hatch.color;
    if a < 0.01 {
        return;
    }
    let mut screening = 1.0;
    let mut style_mm: Option<f64> = None;
    let mut color_overridden = false;
    // A gradient's colours are true colours: a colour-dependent table does not
    // map them, and its white plots white, as in the PDF.
    let is_gradient = matches!(hatch.pattern, HatchPattern::Gradient { .. });
    if !is_wipeout {
        if let Some(table) = context.plot_style {
            if table.is_stb || (hatch.aci > 0 && !is_gradient) {
                if let Some(color) = table.resolve_style_color(hatch.aci) {
                    [r, g, b] = color;
                    color_overridden = true;
                }
                screening = table.resolve_style_screening(hatch.aci);
                style_mm = table.resolve_style_lineweight(hatch.aci).map(|mm| mm as f64);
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
    [r, g, b] = plotted_color([r, g, b], a, screening, context.options);

    if matches!(hatch.pattern, HatchPattern::Pattern(_)) {
        let pen = context.pen(context.lineweight_mm(style_mm, hatch.line_weight_px));
        let fine = crate::output::plot::hatch_with_fine_arcs(hatch);
        let segments = fine.as_ref().unwrap_or(hatch).pattern_segments_for_plot();
        let color = rgb_bytes([r, g, b]);
        let mut styled = false;
        for [p, q] in segments {
            let (a, b) = (context.place(p[0], p[1]), context.place(q[0], q[1]));
            let Some((a, b)) = clip_segment(a, b, context.bounds) else {
                continue;
            };
            let mut points = rounded(&[a, b]);
            if points.len() < 2 {
                // A dot of the pattern: a mark one pen wide.
                let [x, y] = points[0];
                points.push([x.saturating_add(pen.max(1)), y]);
            }
            if !styled {
                stream.color(color);
                stream.weight(pen);
                styled = true;
            }
            stream.polyline(&points);
        }
        return;
    }

    // A plot style colour paints the whole fill.
    if let (HatchPattern::Gradient { color2, .. }, false) = (&hatch.pattern, color_overridden) {
        let second = plotted_color(
            [color2[0], color2[1], color2[2]],
            color2[3],
            screening,
            context.options,
        );
        if let Some(run) = GradientRun::of(hatch, [[r, g, b], second]) {
            emit_gradient(stream, hatch, &run, context);
            return;
        }
        // No frame to run across: the middle colour.
        [r, g, b] = [
            (r + second[0]) * 0.5,
            (g + second[1]) * 0.5,
            (b + second[2]) * 0.5,
        ];
    }
    let color = rgb_bytes([r, g, b]);
    let (vertices, indices) = hatch.fill_mesh();
    let corner = |index: u32| {
        let [x, y] = vertices[index as usize];
        context.place(
            x as f64 + hatch.world_origin[0],
            y as f64 + hatch.world_origin[1],
        )
    };
    for triangle in indices.as_chunks::<3>().0 {
        if triangle
            .iter()
            .any(|index| *index as usize >= vertices.len())
        {
            continue;
        }
        fill_polygon(
            stream,
            color,
            &[
                corner(triangle[0]),
                corner(triangle[1]),
                corner(triangle[2]),
            ],
            context.bounds,
        );
    }
}

/// A gradient fill. The stream has no shading, so the fill is painted in steps
/// of one colour, each on the one before it: a triangle whole in the first
/// step it reaches into, then what of it lies past each further one.
fn emit_gradient(stream: &mut Stream, hatch: &HatchModel, run: &GradientRun, context: &Context) {
    let steps = run.steps(context.map.scale);
    let (vertices, indices) = hatch.fill_mesh();
    // The triangles in the frame of the gradient, with their first step.
    let mut triangles: Vec<(usize, Vec<[f64; 2]>)> = indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|triangle| {
            let corners: Vec<[f64; 2]> = triangle
                .iter()
                .map(|index| Some(run.frame.along(vertices.get(*index as usize)?.map(f64::from))))
                .collect::<Option<_>>()?;
            let shares = corners.iter().map(|&[u, w]| run.contours.share(u, w));
            let first = (shares.fold(1.0, f64::min) * steps.len() as f64) as usize;
            Some((first.min(steps.len() - 1), corners))
        })
        .collect();
    for (step, (outline, color)) in steps.iter().enumerate() {
        triangles.retain(|(first, corners)| {
            let part = match step.cmp(first) {
                std::cmp::Ordering::Less => return true,
                std::cmp::Ordering::Equal => corners.clone(),
                std::cmp::Ordering::Greater => clip_to_convex(corners, outline),
            };
            let placed: Vec<[f64; 2]> = part
                .iter()
                .map(|&[u, w]| {
                    let [x, y] = run.frame.local(u, w);
                    context.place(x + hatch.world_origin[0], y + hatch.world_origin[1])
                })
                .collect();
            fill_strip(stream, rgb_bytes(*color), &placed, context.bounds);
            // A triangle that ends before this step ends before the next.
            part.len() > 2
        });
    }
}

/// A convex polygon filled inside `bounds`, as one strip of triangles that
/// goes from side to side.
fn fill_strip(stream: &mut Stream, color: [u8; 3], polygon: &[[f64; 2]], bounds: [f64; 4]) {
    if polygon.iter().flatten().any(|v| !v.is_finite()) {
        return;
    }
    let points = rounded_ring(&clip_polygon(polygon, bounds));
    let [Some(&a), Some(&b)] = [points.first(), points.get(1)] else {
        return;
    };
    let cross = |c: &[i32; 2]| {
        let [ux, uy] = [b[0] as i64 - a[0] as i64, b[1] as i64 - a[1] as i64];
        let [vx, vy] = [c[0] as i64 - a[0] as i64, c[1] as i64 - a[1] as i64];
        ux * vy - uy * vx
    };
    // A polygon without area draws nothing.
    if points.iter().all(|c| cross(c) == 0) {
        return;
    }
    let strip: Vec<[i32; 2]> = (0..points.len())
        .map(|k| if k % 2 == 0 { points[k / 2] } else { points[points.len() - 1 - k / 2] })
        .collect();
    stream.color(color);
    stream.triangles(&strip);
}

/// A convex polygon filled inside `bounds`, as triangles.
fn fill_polygon(stream: &mut Stream, color: [u8; 3], polygon: &[[f64; 2]], bounds: [f64; 4]) {
    if polygon.iter().flatten().any(|v| !v.is_finite()) {
        return;
    }
    let points = rounded_ring(&clip_polygon(polygon, bounds));
    for k in 1..points.len().saturating_sub(1) {
        let triangle = [points[0], points[k], points[k + 1]];
        let [a, b, c] = triangle.map(|p| [p[0] as i64, p[1] as i64]);
        // A triangle without area draws nothing.
        if (b[0] - a[0]) * (c[1] - a[1]) == (c[0] - a[0]) * (b[1] - a[1]) {
            continue;
        }
        stream.color(color);
        stream.triangles(&triangle);
    }
}

/// The plot stamp in a dark grey, as the PDF backend writes it. It is text, or
/// its glyphs drawn when the page asks for text as outlines and they could be
/// laid out.
fn emit_stamp(stream: &mut Stream, stamp: &Stamp, context: &Context) {
    if let Some(wire) = stamp.outline.as_ref().filter(|wire| {
        context.options.text_as_outlines
            && context
                .glyphs
                .and_then(|glyphs| placed_quads(wire, glyphs))
                .is_some_and(|(quads, _)| !quads.is_empty())
    }) {
        emit_text(stream, wire, context);
        return;
    }
    let text = &stamp.text;
    let em = (text.height * UNITS_PER_MM).round() as i32;
    stream.color([64, 64, 64]);
    // A quarter turn is a quarter of the 65536 steps of a circle. The name
    // stands in quotes in the file.
    let family = if text.font.is_empty() { "Arial".to_string() } else { text.font.replace('\'', "") };
    stream.font(&family, em, if text.vertical { 16384 } else { 0 });
    stream.text(text.at.map(|mm| (mm * UNITS_PER_MM).round() as i32), &text.label);
}

// ── Raster images ───────────────────────────────────────────────────────────

/// The most pixels one image is written with.
const MAX_IMAGE_PIXELS: usize = 1 << 23;

/// The coarsest an image that has to be drawn again is drawn: 8 graphics
/// units a pixel, 150 to the inch, so that its edges stay clean.
const COARSEST_PIXEL: f64 = 8.0;

/// The size of the finest pixel a plot quality writes, in graphics units:
/// 150, 300 and 600 pixels to the inch.
fn finest_pixel(quality: PlotQuality) -> f64 {
    match quality {
        PlotQuality::Low => 8.0,
        PlotQuality::Normal => 4.0,
        PlotQuality::High => 2.0,
    }
}

/// Whether `p` lies in the triangle `a`, `b`, `c`, its edges included.
fn in_triangle(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> bool {
    let side =
        |u: [f64; 2], v: [f64; 2]| (v[0] - u[0]) * (p[1] - u[1]) - (v[1] - u[1]) * (p[0] - u[0]);
    let (ab, bc, ca) = (side(a, b), side(b, c), side(c, a));
    (ab >= 0.0 && bc >= 0.0 && ca >= 0.0) || (ab <= 0.0 && bc <= 0.0 && ca <= 0.0)
}

/// Whether `p` lies inside the closed `ring`.
fn in_ring(p: [f64; 2], ring: &[[f64; 2]]) -> bool {
    let mut inside = false;
    for (k, a) in ring.iter().enumerate() {
        let b = ring[(k + 1) % ring.len()];
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            inside = !inside;
        }
    }
    inside
}

/// The pixels of a raster image.
struct Picture<'a> {
    image: &'a crate::scene::model::image_model::ImageModel,
    /// Its width and height in pixels.
    size: [usize; 2],
    opacity: f64,
}

impl Picture<'_> {
    /// A source pixel as red, green, blue and alpha.
    fn source(&self, col: usize, row: usize) -> [f64; 4] {
        let pixels = &self.image.pixels;
        let k = (row * self.size[0] + col) * 4;
        let alpha = if self.image.use_alpha { pixels[k + 3] } else { 255 };
        [
            pixels[k] as f64,
            pixels[k + 1] as f64,
            pixels[k + 2] as f64,
            alpha as f64,
        ]
    }

    /// What the stream holds for a pixel: blue, green, red and alpha.
    fn stored(&self, [r, g, b, a]: [f64; 4]) -> [u8; 4] {
        [
            b.round() as u8,
            g.round() as u8,
            r.round() as u8,
            (a * self.opacity).round() as u8,
        ]
    }

    /// The colour at a point in pixels across it and down it.
    fn at(&self, across: f64, down: f64) -> [f64; 4] {
        let [width, height] = self.size;
        if self.image.pixelated {
            self.source(
                (across.max(0.0) as usize).min(width - 1),
                (down.max(0.0) as usize).min(height - 1),
            )
        } else {
            // Between the four pixels around it, each by its alpha.
            let (fx, fy) = (across - 0.5, down - 0.5);
            let (left, top) = (fx.floor(), fy.floor());
            let (wx, wy) = (fx - left, fy - top);
            let mut sum = [0.0f64; 4];
            for (dx, dy, weight) in [
                (0.0, 0.0, (1.0 - wx) * (1.0 - wy)),
                (1.0, 0.0, wx * (1.0 - wy)),
                (0.0, 1.0, (1.0 - wx) * wy),
                (1.0, 1.0, wx * wy),
            ] {
                let tap = self.source(
                    ((left + dx).max(0.0) as usize).min(width - 1),
                    ((top + dy).max(0.0) as usize).min(height - 1),
                );
                let share = weight * tap[3];
                sum = [
                    sum[0] + tap[0] * share,
                    sum[1] + tap[1] * share,
                    sum[2] + tap[2] * share,
                    sum[3] + share,
                ];
            }
            if sum[3] > 0.0 {
                [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], sum[3]]
            } else {
                [0.0; 4]
            }
        }
    }
}

/// The columns and rows an image is drawn again in: a pixel as fine as the
/// image's `own`, between what the plot quality asks and what keeps an edge
/// clean, and no finer than fits the limits.
fn grid_of(span: [f64; 2], own: f64, finest: f64) -> (usize, usize) {
    let mut pixel = own.floor().clamp(finest, COARSEST_PIXEL.max(finest));
    let count = |pixel: f64| {
        (
            (span[0] / pixel).ceil() as usize,
            (span[1] / pixel).ceil() as usize,
        )
    };
    loop {
        let (cols, rows) = count(pixel);
        if cols <= u16::MAX as usize && rows <= u16::MAX as usize && cols * rows <= MAX_IMAGE_PIXELS
        {
            return (cols, rows);
        }
        pixel += 1.0;
    }
}

/// A picture that stands upright on the sheet as its own pixels, between its
/// low and high corner.
fn emit_own_pixels(
    stream: &mut Stream,
    picture: &Picture,
    [low_corner, high_corner]: [[f64; 2]; 2],
) {
    let [width, height] = picture.size;
    let mut pixels = Vec::with_capacity(width * height * 4);
    for row in 0..height {
        for col in 0..width {
            pixels.extend_from_slice(&picture.stored(picture.source(col, row)));
        }
    }
    if pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0) {
        return;
    }
    let low = [low_corner[0].round() as i32, low_corner[1].round() as i32];
    let high = [high_corner[0].round() as i32, high_corner[1].round() as i32];
    if high[0] > low[0] && high[1] > low[1] {
        stream.image(low, high, width as u16, height as u16, &pixels);
    }
}

/// A raster image. The stream places an image upright between two corners.
/// One that stands so on the sheet, whole and no finer than the plot quality
/// asks, goes out as its own pixels. Any other (turned, sheared by a view,
/// clipped, cut by the sheet or too fine) is drawn again into the box that
/// holds it, clear where the image does not reach.
fn emit_image(stream: &mut Stream, plot: &PlotImage, context: &Context) -> Result<(), String> {
    let image = &plot.image;
    let (width, height) = (image.width as usize, image.height as usize);
    let expected = width.checked_mul(height).and_then(|n| n.checked_mul(4));
    if width == 0 || height == 0 || expected != Some(image.pixels.len()) {
        return Err("Cannot plot bitmap: dimensions do not match its RGBA pixels.".into());
    }
    if image.verts.len() < 3 || !image.verts.len().is_multiple_of(3) {
        return Err("Cannot plot bitmap: incomplete triangle geometry.".into());
    }
    let place = |high: [f32; 3], low: [f32; 3]| {
        context.place(
            high[0] as f64 + low[0] as f64,
            high[1] as f64 + low[1] as f64,
        )
    };
    let corners: [[f64; 2]; 4] =
        std::array::from_fn(|k| place(image.corners[k], image.corners_low[k]));
    let region: Vec<[f64; 2]> = image
        .verts
        .iter()
        .map(|v| place(v.pos, v.pos_low))
        .collect();
    let clips: Vec<Vec<[f64; 2]>> = plot
        .clips
        .iter()
        .map(|ring| ring.iter().map(|p| context.place(p[0], p[1])).collect())
        .collect();
    if !image.opacity.is_finite()
        || clips.iter().any(|ring| ring.len() < 3)
        || corners
            .iter()
            .chain(&region)
            .chain(clips.iter().flatten())
            .flatten()
            .any(|v| !v.is_finite())
    {
        return Err("Cannot plot bitmap: invalid coordinates, clip boundary, or opacity.".into());
    }
    let opacity = f64::from(plot.plotted_opacity(context.options.transparency));
    if opacity <= 0.0 {
        return Ok(());
    }
    let picture = Picture {
        image,
        size: [width, height],
        opacity,
    };

    // The picture's axes on the sheet: along its rows and up its columns.
    let along = [corners[1][0] - corners[0][0], corners[1][1] - corners[0][1]];
    let up = [corners[3][0] - corners[0][0], corners[3][1] - corners[0][1]];
    let area = along[0] * up[1] - along[1] * up[0];
    if area.abs() < 1e-9 {
        // Seen edge on, it covers nothing.
        return Ok(());
    }
    let shown: f64 = region
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| {
            ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]))
                .abs()
                / 2.0
        })
        .sum();
    let finest = finest_pixel(context.options.quality);
    let b = context.bounds;
    let upright = along[1].abs() <= 0.5 && up[0].abs() <= 0.5 && along[0] > 0.0 && up[1] > 0.0;
    let whole = clips.is_empty()
        && shown >= area.abs() * 0.999
        && corners[0][0] >= b[0]
        && corners[0][1] >= b[1]
        && corners[2][0] <= b[2]
        && corners[2][1] <= b[3];
    let coarse_enough = along[0] / width as f64 >= finest * 0.999
        && up[1] / height as f64 >= finest * 0.999
        && width <= u16::MAX as usize
        && height <= u16::MAX as usize
        && width * height <= MAX_IMAGE_PIXELS;
    if upright && whole && coarse_enough {
        emit_own_pixels(stream, &picture, [corners[0], corners[2]]);
        return Ok(());
    }

    // The box of what shows, on whole graphics units inside the sheet.
    let reach = |axis: usize, most: bool| {
        region.iter().map(|p| p[axis]).fold(
            if most {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            },
            if most { f64::max } else { f64::min },
        )
    };
    let x0 = reach(0, false).floor().max(b[0].ceil());
    let y0 = reach(1, false).floor().max(b[1].ceil());
    let x1 = reach(0, true).ceil().min(b[2].floor());
    let y1 = reach(1, true).ceil().min(b[3].floor());
    if !(x1 > x0 && y1 > y0) {
        return Ok(());
    }
    let own = (along[0].hypot(along[1]) / width as f64).min(up[0].hypot(up[1]) / height as f64);
    let (cols, rows) = grid_of([x1 - x0, y1 - y0], own, finest);
    // The grid fills the box from edge to edge, so its pixels are a hair
    // off square.
    let (wide, tall) = ((x1 - x0) / cols as f64, (y1 - y0) / rows as f64);
    let mut pixels = vec![0u8; cols * rows * 4];
    let mut any = false;
    for row in 0..rows {
        let y = y1 - (row as f64 + 0.5) * tall;
        for col in 0..cols {
            let at = [x0 + (col as f64 + 0.5) * wide, y];
            if !region
                .as_chunks::<3>()
                .0
                .iter()
                .any(|t| in_triangle(at, t[0], t[1], t[2]))
                || !clips.iter().all(|ring| in_ring(at, ring))
            {
                continue;
            }
            // Where the point lies in the picture: across it and down it.
            let d = [at[0] - corners[0][0], at[1] - corners[0][1]];
            let across = (d[0] * up[1] - d[1] * up[0]) / area * width as f64;
            let down = (1.0 - (along[0] * d[1] - along[1] * d[0]) / area) * height as f64;
            let value = picture.stored(picture.at(across, down));
            any |= value[3] != 0;
            let k = (row * cols + col) * 4;
            pixels[k..k + 4].copy_from_slice(&value);
        }
    }
    if any {
        let (low, high) = ([x0 as i32, y0 as i32], [x1 as i32, y1 as i32]);
        stream.image(low, high, cols as u16, rows as u16, &pixels);
    }
    Ok(())
}

// ── Text ────────────────────────────────────────────────────────────────────

/// What a glyph quad of a wire draws.
enum PlacedQuad<'a> {
    /// A glyph of the atlas and the basis that places its geometry.
    Glyph(&'a GlyphExport, QuadBasis),
    /// The atlas' solid tile, by its corners: an underline, overline or
    /// strike bar.
    Bar([[f64; 2]; 4]),
}

/// The visible glyph quads of a wire against the atlas they were laid out
/// on, each with its colour, and whether the wire's clip left any out. `None`
/// when one of them cannot be placed: the wire's runs then stand for all of its
/// text.
#[allow(clippy::type_complexity)]
fn placed_quads<'a>(
    wire: &WireModel,
    glyphs: &'a GlyphSnapshot,
) -> Option<(Vec<(PlacedQuad<'a>, [f32; 4])>, bool)> {
    if !wire.text_verts.len().is_multiple_of(4) {
        return None;
    }
    let finite = |point: &[f32; 2]| point.iter().all(|v| v.is_finite());
    let mut placed = Vec::with_capacity(wire.text_verts.len() / 4);
    let mut cut = false;
    for quad in glyph_to_world::wire_quads(wire) {
        let color = quad[0].color;
        if !color[3].is_finite() {
            return None;
        }
        if color[3] < 0.01 {
            continue;
        }
        // Lower left, lower right, upper right, upper left.
        let corners = [0, 1, 2, 3].map(|index| {
            let vertex = &quad[index];
            [
                vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
                vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
            ]
        });
        if corners.iter().flatten().any(|v| !v.is_finite()) {
            return None;
        }
        // The stream has no clip: a glyph shows whole, or, when its middle is
        // outside the viewport or behind a face, not at all.
        if let Some(ring) = wire.plot_clip.as_deref() {
            let middle = [0, 1].map(|axis| corners.iter().map(|c| c[axis]).sum::<f64>() / 4.0);
            if !shows_at(ring, middle) {
                cut = true;
                continue;
            }
        }
        let key = glyph_to_world::quad_uv_key(quad);
        if let Some(glyph) = glyphs.glyph(key) {
            let basis = QuadBasis::of(quad, glyph)?;
            let drawable = if glyph.fill_tris.is_empty() {
                glyph.strokes.iter().any(|stroke| !stroke.is_empty())
                    && glyph.strokes.iter().flatten().all(finite)
            } else {
                glyph.fill_tris.len().is_multiple_of(3) && glyph.fill_tris.iter().all(finite)
            };
            if !drawable || !finite(&glyph.plane_min) || !finite(&glyph.plane_max) {
                return None;
            }
            placed.push((PlacedQuad::Glyph(glyph, basis), color));
        } else if key == glyphs.solid_key {
            placed.push((PlacedQuad::Bar(corners), color));
        } else {
            return None;
        }
    }
    Some((placed, cut))
}

/// Whether a clip lets a point show, by the even-odd rule. The outline of what a
/// dense mesh leaves of a text may have any number of points.
fn shows_at(ring: &[[f64; 2]], [x, y]: [f64; 2]) -> bool {
    let sides = ring.iter().zip(ring.iter().cycle().skip(1));
    let crossed = |(a, b): &(&[f64; 2], &[f64; 2])| {
        (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
    };
    sides.filter(crossed).count() % 2 == 1
}

/// Whether one of `runs` can stand for a glyph placed on `basis`. A run
/// carries a font, a height and a rotation: the glyph has to stand square
/// and unmirrored on a run's baseline, as wide for its height as its font
/// makes it. A width factor, an oblique angle, a mirrored glyph or one seen
/// from the side, as through a viewport that looks at its plane askew, is
/// beyond a run.
fn run_can_place(basis: &QuadBasis, runs: &[SearchableTextRun]) -> bool {
    let along = [basis.br[0] - basis.bl[0], basis.br[1] - basis.bl[1]];
    let up = [basis.tl[0] - basis.bl[0], basis.tl[1] - basis.bl[1]];
    let (length, height) = (along[0].hypot(along[1]), up[0].hypot(up[1]));
    let [plane_w, plane_h] = basis.plane_size();
    if !(length > 0.0 && height > 0.0 && plane_w.abs() > 0.0 && plane_h.abs() > 0.0) {
        return false;
    }
    let square = (along[0] * up[0] + along[1] * up[1]).abs() <= 0.01 * length * height;
    let unmirrored = along[0] * up[1] - along[1] * up[0] > 0.0;
    let (wide, high) = (length / plane_w.abs(), height / plane_h.abs());
    let even = (wide - high).abs() <= 0.02 * wide.max(high);
    let turn = along[1].atan2(along[0]);
    square
        && unmirrored
        && even
        && runs.iter().any(|run| {
            let apart = (turn - run.rotation as f64).rem_euclid(std::f64::consts::TAU);
            apart.min(std::f64::consts::TAU - apart) <= 0.005
        })
}

/// A wire's text. A font of pen strokes has no outline a reader could load
/// by its name, so its glyphs are drawn: strokes with the pen the screen
/// gives them. Text in an outline font stays text, in its font, while a run
/// can place its glyphs ([`run_can_place`]) and the page does not ask for
/// `text_as_outlines`; else its glyphs are drawn filled. Underline, overline
/// and strike bars are drawn either way.
fn emit_text(stream: &mut Stream, wire: &WireModel, context: &Context) {
    let mut style_color: Option<[f32; 3]> = None;
    let mut style_mm: Option<f64> = None;
    let mut screening = 1.0;
    if let Some(table) = context.plot_style {
        if wire.aci > 0 || table.is_stb {
            style_color = table.resolve_style_color(wire.aci);
            screening = table.resolve_style_screening(wire.aci);
            if context.options.object_lineweights {
                style_mm = table.resolve_style_lineweight(wire.aci).map(|mm| mm as f64);
            }
        }
    }
    let plotted = |[r, g, b, a]: [f32; 4]| {
        let rgb = style_color.unwrap_or_else(|| object_to_paper(wire.aci, [r, g, b]));
        rgb_bytes(plotted_color(rgb, a, screening, context.options))
    };

    let (quads, cut) = context
        .glyphs
        .and_then(|glyphs| placed_quads(wire, glyphs))
        .unwrap_or_default();
    // One glyph that has to be drawn and the wire's text is drawn whole, so
    // that none of it is written twice. A run cannot leave a glyph out: one that
    // the clip hides, or that whoever cut the text took away.
    let written = |run: &SearchableTextRun| run.text.chars().filter(|c| !c.is_whitespace()).count();
    let written: usize = wire.searchable_text.iter().map(written).sum();
    let glyphs = quads.iter().filter(|(quad, _)| matches!(quad, PlacedQuad::Glyph(..))).count();
    let cut = cut || (wire.plot_clip.is_some() && written > glyphs);
    let drawn = cut || quads.iter().any(|(quad, _)| match quad {
        PlacedQuad::Glyph(glyph, basis) => {
            context.options.text_as_outlines
                || glyph.fill_tris.is_empty()
                || !run_can_place(basis, &wire.searchable_text)
        }
        PlacedQuad::Bar(_) => false,
    });
    for (quad, color) in &quads {
        let color = plotted(*color);
        match quad {
            PlacedQuad::Bar(corners) => {
                let corners = corners.map(|[x, y]| context.place(x, y));
                fill_polygon(stream, color, &corners, context.bounds);
            }
            PlacedQuad::Glyph(..) if !drawn => {}
            PlacedQuad::Glyph(glyph, basis) if !glyph.fill_tris.is_empty() => {
                for triangle in glyph.fill_tris.as_chunks::<3>().0 {
                    let corners: Vec<[f64; 2]> = triangle
                        .iter()
                        .map(|point| {
                            let [x, y] = basis.world(point);
                            context.place(x, y)
                        })
                        .collect();
                    fill_polygon(stream, color, &corners, context.bounds);
                }
            }
            PlacedQuad::Glyph(glyph, basis) => {
                // The pen of the object's lines; a bold glyph's is 1.7 times
                // as wide.
                let width_mm = context.lineweight_mm(style_mm, wire.line_weight_px)
                    * if glyph.bold { 1.7 } else { 1.0 };
                let pen = context.pen(width_mm);
                for stroke in &glyph.strokes {
                    let points: Vec<[f64; 2]> = stroke
                        .iter()
                        .map(|point| {
                            let [x, y] = basis.world(point);
                            context.place(x, y)
                        })
                        .collect();
                    let pieces = match points[..] {
                        // A stroke of one point is a dot: a mark one pen wide.
                        [[x, y]] => {
                            let half = pen as f64 / 2.0;
                            clip_polyline(&[[x - half, y], [x + half, y]], context.bounds)
                        }
                        _ => clip_polyline(&points, context.bounds),
                    };
                    for piece in pieces {
                        let piece = rounded(&piece);
                        if piece.len() < 2 {
                            continue;
                        }
                        stream.color(color);
                        stream.weight(pen);
                        stream.polyline(&piece);
                    }
                }
            }
        }
    }
    if drawn {
        return;
    }

    let page_turn = (context.map.rotation_deg as f64).to_radians();
    for run in &wire.searchable_text {
        if run.text.is_empty() || run.height <= 0.0 || !run.height.is_finite() {
            continue;
        }
        let origin = context.place(run.origin[0], run.origin[1]);
        let b = context.bounds;
        if !(origin[0].is_finite() && origin[1].is_finite())
            || origin[0] < b[0]
            || origin[0] > b[2]
            || origin[1] < b[1]
            || origin[1] > b[3]
        {
            continue;
        }
        let color = plotted(run.color);
        // The run's height is its capitals'; the stream's font height is the em.
        let em = (run.height as f64 * context.map.scale * UNITS_PER_MM / CAP_PER_EM)
            .round()
            .clamp(1.0, i32::MAX as f64) as i32;
        let turn = (run.rotation as f64 + page_turn).rem_euclid(std::f64::consts::TAU);
        let rotation = (turn / std::f64::consts::TAU * 65536.0).round() as u32 % 65536;
        stream.color(color);
        stream.font(&font_family(&run.font), em, rotation as u16);
        stream.text(
            [origin[0].round() as i32, origin[1].round() as i32],
            &run.text,
        );
    }
}

/// The font a run is named by in the stream: its family, without the code
/// page and big-font parts a resolved stroke font carries.
fn font_family(name: &str) -> String {
    let family = name
        .split([
            crate::scene::text::font_face::BIG_FONT_SEP,
            crate::scene::text::font_face::CODE_PAGE_SEP,
        ])
        .next()
        .unwrap_or(name)
        .trim();
    let family: String = family
        .chars()
        .filter(|c| !matches!(c, '\'' | '(' | ')' | '\\') && !c.is_control())
        .collect();
    if family.is_empty() {
        "Arial".to_string()
    } else {
        family
    }
}

// ── Cutting to the sheet ────────────────────────────────────────────────────

/// The part of a segment inside `bounds` (min x, min y, max x, max y).
fn clip_segment(a: [f64; 2], b: [f64; 2], bounds: [f64; 4]) -> Option<([f64; 2], [f64; 2])> {
    if [a[0], a[1], b[0], b[1]].iter().any(|v| !v.is_finite()) {
        return None;
    }
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [
        (-dx, a[0] - bounds[0]),
        (dx, bounds[2] - a[0]),
        (-dy, a[1] - bounds[1]),
        (dy, bounds[3] - a[1]),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            if t > t1 {
                return None;
            }
            t0 = t0.max(t);
        } else {
            if t < t0 {
                return None;
            }
            t1 = t1.min(t);
        }
    }
    // An end that is not cut stays the very point it was, so the pieces of
    // a polyline still meet.
    let at = |t: f64| {
        if t <= 0.0 {
            a
        } else if t >= 1.0 {
            b
        } else {
            [a[0] + dx * t, a[1] + dy * t]
        }
    };
    Some((at(t0), at(t1)))
}

/// A polyline as the pieces of it inside `bounds`.
fn clip_polyline(points: &[[f64; 2]], bounds: [f64; 4]) -> Vec<Vec<[f64; 2]>> {
    let mut pieces: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut piece: Vec<[f64; 2]> = Vec::new();
    for pair in points.windows(2) {
        match clip_segment(pair[0], pair[1], bounds) {
            Some((a, b)) => {
                if piece.last() != Some(&a) {
                    if piece.len() > 1 {
                        pieces.push(std::mem::take(&mut piece));
                    }
                    piece.clear();
                    piece.push(a);
                }
                piece.push(b);
            }
            None => {
                if piece.len() > 1 {
                    pieces.push(std::mem::take(&mut piece));
                }
                piece.clear();
            }
        }
    }
    if piece.len() > 1 {
        pieces.push(piece);
    }
    pieces
}

/// A convex polygon cut to `bounds`.
fn clip_polygon(polygon: &[[f64; 2]], bounds: [f64; 4]) -> Vec<[f64; 2]> {
    let mut ring = polygon.to_vec();
    // Each side of the rectangle in turn: the axis, the limit, and whether
    // inside is above it.
    for (axis, limit, above) in [
        (0, bounds[0], true),
        (0, bounds[2], false),
        (1, bounds[1], true),
        (1, bounds[3], false),
    ] {
        if ring.is_empty() {
            break;
        }
        let inside = |p: &[f64; 2]| {
            if above {
                p[axis] >= limit
            } else {
                p[axis] <= limit
            }
        };
        let mut cut = Vec::with_capacity(ring.len() + 4);
        for index in 0..ring.len() {
            let (from, to) = (ring[index], ring[(index + 1) % ring.len()]);
            if inside(&from) {
                cut.push(from);
            }
            if inside(&from) != inside(&to) {
                let t = (limit - from[axis]) / (to[axis] - from[axis]);
                let mut crossing = [
                    from[0] + (to[0] - from[0]) * t,
                    from[1] + (to[1] - from[1]) * t,
                ];
                crossing[axis] = limit;
                cut.push(crossing);
            }
        }
        ring = cut;
    }
    ring
}

/// The part of a convex polygon inside another, whose points run
/// counter-clockwise.
fn clip_to_convex(polygon: &[[f64; 2]], outline: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut ring = polygon.to_vec();
    for (k, a) in outline.iter().enumerate() {
        let b = outline[(k + 1) % outline.len()];
        // How far left of the edge a point lies.
        let inside =
            |p: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let mut cut = Vec::with_capacity(ring.len() + 1);
        for index in 0..ring.len() {
            let (from, to) = (ring[index], ring[(index + 1) % ring.len()]);
            let (at_from, at_to) = (inside(from), inside(to));
            if at_from >= 0.0 {
                cut.push(from);
            }
            if (at_from >= 0.0) != (at_to >= 0.0) {
                let t = at_from / (at_from - at_to);
                cut.push([from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t]);
            }
        }
        ring = cut;
    }
    ring
}

/// Points on the stream's integer grid, without repeats in a row.
fn rounded(points: &[[f64; 2]]) -> Vec<[i32; 2]> {
    let mut out: Vec<[i32; 2]> = Vec::with_capacity(points.len());
    for p in points {
        if !p[0].is_finite() || !p[1].is_finite() {
            continue;
        }
        let q = [p[0].round() as i32, p[1].round() as i32];
        if out.last() != Some(&q) {
            out.push(q);
        }
    }
    out
}

/// [`rounded`] for a closed ring: its last point is not its first again.
fn rounded_ring(points: &[[f64; 2]]) -> Vec<[i32; 2]> {
    let mut out = rounded(points);
    while out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    out
}

// ── The W2D stream ──────────────────────────────────────────────────────────

/// A W2D stream being written. Coordinates are relative: each point is
/// given from the one before it, across opcodes, so the writer keeps where
/// the last one ended. Colour, pen and font are written when they change.
struct Stream {
    out: Vec<u8>,
    at: [i32; 2],
    color: Option<[u8; 3]>,
    weight: Option<i32>,
    font_name: Option<String>,
    font: Option<(i32, u16)>,
    /// How many images the stream holds: each is numbered.
    images: i32,
}

impl Stream {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            at: [0, 0],
            color: None,
            weight: None,
            font_name: None,
            font: None,
            images: 0,
        }
    }

    /// An extended ASCII opcode: "(Name operands)".
    fn extended(&mut self, body: &str) {
        self.out.push(b'(');
        self.out.extend_from_slice(body.as_bytes());
        self.out.push(b')');
    }

    fn color(&mut self, rgb: [u8; 3]) {
        if self.color != Some(rgb) {
            self.out.push(0x03);
            self.out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            self.color = Some(rgb);
        }
    }

    fn weight(&mut self, weight: i32) {
        if self.weight != Some(weight) {
            self.out.push(0x17);
            self.out.extend_from_slice(&weight.to_le_bytes());
            self.weight = Some(weight);
        }
    }

    /// A count of points or characters: a byte, or zero and sixteen bits
    /// holding what is past 256.
    fn count(&mut self, count: usize) {
        if count <= 255 {
            self.out.push(count as u8);
        } else {
            self.out.push(0);
            self.out
                .extend_from_slice(&((count - 256) as u16).to_le_bytes());
        }
    }

    /// `points` under one opcode, each relative to the point before it:
    /// `short` with 16-bit steps when every step fits, `wide` with 32-bit
    /// steps otherwise.
    fn run(&mut self, short: u8, wide: u8, points: &[[i32; 2]]) {
        let mut from = self.at;
        let steps: Vec<[i32; 2]> = points
            .iter()
            .map(|p| {
                let step = [p[0].wrapping_sub(from[0]), p[1].wrapping_sub(from[1])];
                from = *p;
                step
            })
            .collect();
        let fits = steps.iter().flatten().all(|v| i16::try_from(*v).is_ok());
        self.out.push(if fits { short } else { wide });
        self.count(points.len());
        for [dx, dy] in steps {
            if fits {
                self.out.extend_from_slice(&(dx as i16).to_le_bytes());
                self.out.extend_from_slice(&(dy as i16).to_le_bytes());
            } else {
                self.out.extend_from_slice(&dx.to_le_bytes());
                self.out.extend_from_slice(&dy.to_le_bytes());
            }
        }
        self.at = from;
    }

    /// A polyline through `points`, split where it outgrows one count; each
    /// piece starts on the point the one before ended on.
    fn polyline(&mut self, points: &[[i32; 2]]) {
        let mut start = 0;
        while start + 1 < points.len() {
            let end = (start + MAX_COUNT).min(points.len());
            self.run(0x10, b'p', &points[start..end]);
            start = end - 1;
        }
    }

    /// A strip of filled triangles: each point closes one with the two
    /// before it.
    fn triangles(&mut self, points: &[[i32; 2]]) {
        if (3..=MAX_COUNT).contains(&points.len()) {
            self.run(0x14, b't', points);
        }
    }

    /// A raster image upright between its lower left and upper right
    /// corners: `cols` by `rows` pixels of four bytes each (blue, green, red,
    /// alpha), rows from the top. Its corners are given like every point,
    /// each from the one before, and leave the current point on the upper
    /// right one. The point is then set outright, for a reader that passes
    /// the image over and has not followed its corners.
    fn image(&mut self, low: [i32; 2], high: [i32; 2], cols: u16, rows: u16, pixels: &[u8]) {
        self.images += 1;
        // The opcode, the grid, the corners, the number and the data's size.
        let header = 2 + 2 + 2 + 16 + 4 + 4;
        self.out.push(b'{');
        self.out
            .extend_from_slice(&((header + pixels.len() + 1) as i32).to_le_bytes());
        self.out.extend_from_slice(&0x0007u16.to_le_bytes());
        self.out.extend_from_slice(&cols.to_le_bytes());
        self.out.extend_from_slice(&rows.to_le_bytes());
        for step in [
            low[0].wrapping_sub(self.at[0]),
            low[1].wrapping_sub(self.at[1]),
            high[0].wrapping_sub(low[0]),
            high[1].wrapping_sub(low[1]),
        ] {
            self.out.extend_from_slice(&step.to_le_bytes());
        }
        self.out.extend_from_slice(&self.images.to_le_bytes());
        self.out
            .extend_from_slice(&(pixels.len() as i32).to_le_bytes());
        self.out.extend_from_slice(pixels);
        self.out.push(b'}');
        self.at = high;
        self.out.push(b'O');
        self.out.extend_from_slice(&high[0].to_le_bytes());
        self.out.extend_from_slice(&high[1].to_le_bytes());
    }

    /// The font of the text that follows: its family, em height in graphics
    /// units and rotation in 65536ths of a turn.
    fn font(&mut self, family: &str, em: i32, rotation: u16) {
        if self.font_name.as_deref() != Some(family) {
            self.extended(&format!("FontExtension '{family}' '{family}'"));
            self.font_name = Some(family.to_string());
            self.font = None;
        }
        if self.font != Some((em, rotation)) {
            // The fields the mask names, in its bit order: character set,
            // family class (swiss), height and rotation.
            self.out.push(0x06);
            self.out.extend_from_slice(&0x006au16.to_le_bytes());
            self.out.push(0);
            self.out.push(32);
            self.out.extend_from_slice(&em.to_le_bytes());
            self.out.extend_from_slice(&rotation.to_le_bytes());
            self.font = Some((em, rotation));
        }
    }

    /// Text with its baseline starting at `origin`.
    fn text(&mut self, origin: [i32; 2], text: &str) {
        self.out.push(b'x');
        self.out
            .extend_from_slice(&origin[0].wrapping_sub(self.at[0]).to_le_bytes());
        self.out
            .extend_from_slice(&origin[1].wrapping_sub(self.at[1]).to_le_bytes());
        self.at = origin;
        let plain = text
            .bytes()
            .all(|b| (0x20..0x7f).contains(&b) && b != b'\'' && b != b'\\');
        if plain {
            self.out.push(b'\'');
            self.out.extend_from_slice(text.as_bytes());
            self.out.push(b'\'');
        } else {
            // What is not plain goes between braces: a 32-bit count of
            // characters and their UTF-16 units.
            let units: Vec<u16> = text.encode_utf16().collect();
            self.out.push(b'{');
            self.out
                .extend_from_slice(&(units.len() as i32).to_le_bytes());
            for unit in units {
                self.out.extend_from_slice(&unit.to_le_bytes());
            }
            self.out.push(b'}');
        }
    }
}

#[cfg(test)]
mod tests;
