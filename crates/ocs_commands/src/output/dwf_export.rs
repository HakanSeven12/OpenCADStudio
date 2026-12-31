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
use crate::output::plot::{
    GradientRun, PlotImage, PlotOptions, PlotPage, PlotQuality, PlotWire,
};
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

enum DrawItem<'a> {
    WireFill(&'a PlotWire),
    Hatch(&'a HatchModel),
    Image(&'a PlotImage),
    Wire(&'a PlotWire),
    Text(&'a PlotWire),
}

/// The page's content in the order the PDF and SVG backends draw it: by
/// depth, fills under hatches under lines under text.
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
    for (wires, hatches, wipeouts, images) in [
        (first_wires, first_hatches, first_wipeouts, first_images),
        (second_wires, second_hatches, second_wipeouts, second_images),
    ] {
        let mut items =
            Vec::with_capacity(wires.len() * 2 + hatches.len() + wipeouts.len() + images.len());
        let mut sequence = 0usize;
        let joined = crate::output::plot::join_bands(wires);
        for wire in joined.iter().map(|wire| &**wire) {
            if !wire.wire.fill_tris.is_empty() {
                items.push((wire.draw_depth, 0u8, sequence, DrawItem::WireFill(wire)));
                sequence += 1;
            }
            items.push((wire.draw_depth, 2u8, sequence, DrawItem::Wire(wire)));
            sequence += 1;
            if !wire.wire.searchable_text.is_empty() || !wire.wire.text_verts.is_empty() {
                items.push((wire.draw_depth, 3u8, sequence, DrawItem::Text(wire)));
                sequence += 1;
            }
        }
        for hatch in wipeouts.iter().chain(hatches.iter()) {
            items.push((hatch.draw_depth, 1u8, sequence, DrawItem::Hatch(hatch)));
            sequence += 1;
        }
        for image in images {
            let depth = image.image.draw_depth;
            items.push((depth, 1u8, sequence, DrawItem::Image(image)));
            sequence += 1;
        }
        items.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        for (_, _, _, item) in items {
            let plot_style = match &item {
                DrawItem::WireFill(w) | DrawItem::Wire(w) | DrawItem::Text(w) => {
                    plot_styles.table(content.wire_plot_style(&w.wire))
                }
                DrawItem::Hatch(h) => plot_styles.table(content.hatch_plot_style(h)),
                DrawItem::Image(_) => None,
            };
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
    for (index, triangle) in wire.fill_tris.chunks_exact(3).enumerate() {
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
    for triangle in indices.chunks_exact(3) {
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
        .chunks_exact(3)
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
    // A source pixel as red, green, blue and alpha.
    let source = |col: usize, row: usize| -> [f64; 4] {
        let k = (row * width + col) * 4;
        let alpha = if image.use_alpha {
            image.pixels[k + 3]
        } else {
            255
        };
        [
            image.pixels[k] as f64,
            image.pixels[k + 1] as f64,
            image.pixels[k + 2] as f64,
            alpha as f64,
        ]
    };
    // What the stream holds for a pixel: blue, green, red and alpha.
    let stored = |[r, g, b, a]: [f64; 4]| {
        [
            b.round() as u8,
            g.round() as u8,
            r.round() as u8,
            (a * opacity).round() as u8,
        ]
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
        .chunks_exact(3)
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
        let mut pixels = Vec::with_capacity(width * height * 4);
        for row in 0..height {
            for col in 0..width {
                pixels.extend_from_slice(&stored(source(col, row)));
            }
        }
        if pixels.chunks_exact(4).all(|pixel| pixel[3] == 0) {
            return Ok(());
        }
        let low = [corners[0][0].round() as i32, corners[0][1].round() as i32];
        let high = [corners[2][0].round() as i32, corners[2][1].round() as i32];
        if high[0] > low[0] && high[1] > low[1] {
            stream.image(low, high, width as u16, height as u16, &pixels);
        }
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
    // A pixel as fine as the image's own, between what the plot quality
    // asks and what keeps an edge clean, and no finer than fits the limits.
    let own = (along[0].hypot(along[1]) / width as f64).min(up[0].hypot(up[1]) / height as f64);
    let mut pixel = own.floor().clamp(finest, COARSEST_PIXEL.max(finest));
    let count = |pixel: f64| {
        (
            ((x1 - x0) / pixel).ceil() as usize,
            ((y1 - y0) / pixel).ceil() as usize,
        )
    };
    loop {
        let (cols, rows) = count(pixel);
        if cols <= u16::MAX as usize && rows <= u16::MAX as usize && cols * rows <= MAX_IMAGE_PIXELS
        {
            break;
        }
        pixel += 1.0;
    }
    let (cols, rows) = count(pixel);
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
                .chunks_exact(3)
                .any(|t| in_triangle(at, t[0], t[1], t[2]))
                || !clips.iter().all(|ring| in_ring(at, ring))
            {
                continue;
            }
            // Where the point lies in the picture: across it and down it.
            let d = [at[0] - corners[0][0], at[1] - corners[0][1]];
            let across = (d[0] * up[1] - d[1] * up[0]) / area * width as f64;
            let down = (1.0 - (along[0] * d[1] - along[1] * d[0]) / area) * height as f64;
            let value = if image.pixelated {
                source(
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
                    let tap = source(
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
            };
            let value = stored(value);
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
                for triangle in glyph.fill_tris.chunks_exact(3) {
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
mod tests {
    use super::*;
    use crate::output::plot::{PlotContent, PlotImage, PlotOptions, PlotQuality, PlotWire};
    use crate::scene::model::hatch_model::{GradientKind, HatchModel, HatchPattern, PatFamily};
    use crate::scene::model::image_model::{ImageModel, ImageQuadVertex};
    use crate::scene::model::underlay_vector::dwf as reader;
    use crate::scene::model::underlay_vector::{Segment, Sheet, SubPath};
    use crate::scene::WireModel;
    use std::io::Read;

    /// One graphics unit on paper, in millimetres: what a coordinate may be
    /// off by after rounding to the stream's integers.
    const UNIT_MM: f64 = 25.4 / 1200.0;

    fn page(content: PlotContent, w: f64, h: f64) -> PlotPage {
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

    fn wire(points: Vec<[f32; 3]>, color: [f32; 4]) -> WireModel {
        WireModel::solid("1A".to_string(), points, color, false)
    }

    fn wires(list: Vec<WireModel>) -> PlotContent {
        PlotContent {
            wires: std::sync::Arc::new(
                list.into_iter()
                    .map(|wire| PlotWire {
                        wire,
                        draw_depth: 0.5,
                    })
                    .collect(),
            ),
            ..Default::default()
        }
    }

    fn square_hatch(pattern: HatchPattern, name: &str, color: [f32; 4]) -> HatchModel {
        HatchModel {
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
            name: name.to_string(),
            color,
            aci: 0,
            line_weight_px: 1.0,
            angle_offset: 0.0,
            scale: 1.0,
            draw_depth: 0.3,
        }
    }

    fn run(text: &str, origin: [f64; 2], height: f32, rotation: f32, font: &str) -> WireModel {
        let mut wire = WireModel::default();
        wire.searchable_text = vec![SearchableTextRun {
            text: text.to_string(),
            origin: [origin[0], origin[1], 0.0],
            height,
            rotation,
            color: [0.0, 0.0, 1.0, 1.0],
            bold: false,
            font: font.to_string(),
            adv_width: 10.0,
            ..Default::default()
        }];
        wire
    }

    /// The page as the sheet "Model" of a package, read back by the underlay
    /// reader.
    fn read(page: &PlotPage) -> Sheet {
        let bytes = build_dwf(
            &[DwfSheet {
                name: "Model",
                page,
            }],
            None,
        )
        .expect("builds");
        reader::sheet(&bytes, "Model").expect("the reader opens the sheet")
    }

    /// [`read`] with the glyphs of the atlas the page's text was laid out on.
    fn read_with(page: &PlotPage, glyphs: &GlyphSnapshot) -> Sheet {
        let bytes = build_dwf_with_glyphs(
            &[DwfSheet {
                name: "Model",
                page,
            }],
            None,
            Some(glyphs),
            &[],
        )
        .expect("builds");
        reader::sheet(&bytes, "Model").expect("the reader opens the sheet")
    }

    /// `text` 10 high at (20, 20) in a font of pen strokes: its glyph quads,
    /// the run the search layer carries for it and the atlas it was laid out
    /// on. An atlas of its own, so no other test moves its tiles.
    fn pen_text(text: &str) -> (WireModel, GlyphSnapshot) {
        laid_out(text, 0.0, 1.0, 0.0)
    }

    /// [`pen_text`] turned by `rotation`, with a width factor and an oblique
    /// angle; its run is turned with it.
    fn laid_out(
        text: &str,
        rotation: f32,
        width_factor: f32,
        oblique: f32,
    ) -> (WireModel, GlyphSnapshot) {
        let mut atlas = crate::scene::text::sdf_atlas::GlyphAtlas::new(256, 256);
        let (quads, _) = crate::scene::text::glyph_quads::layout_glyph_quads(
            &mut atlas,
            10.0,
            rotation,
            width_factor,
            oblique,
            1.0,
            "txt",
            false,
            text,
        );
        let mut wire = run(text, [20.0, 20.0], 10.0, rotation, "txt");
        crate::scene::pipeline::text_gpu::push_glyph_vertices(
            &mut wire.text_verts,
            &quads,
            [20.0, 20.0, 0.0],
            1.0,
            [0.0, 0.0, 1.0, 1.0],
            0.0,
        );
        (wire, GlyphSnapshot::from_atlas(&atlas))
    }

    /// Makes a glyph of the atlas a filled one: the lower right half of its
    /// tile.
    fn fill_half(glyph: &mut crate::scene::text::sdf_atlas::GlyphExport) {
        let (low, high) = (glyph.plane_min, glyph.plane_max);
        glyph.fill_tris = vec![low, [high[0], low[1]], high];
    }

    /// The corners of a glyph quad: lower left, lower right, upper right,
    /// upper left.
    fn quad_corners(quad: &[crate::scene::pipeline::text_gpu::TextVertex]) -> [[f64; 2]; 4] {
        [0, 1, 2, 3].map(|index| {
            let vertex = &quad[index];
            [
                vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
                vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
            ]
        })
    }

    /// The area of a glyph quad.
    fn quad_area(quad: &[crate::scene::pipeline::text_gpu::TextVertex]) -> f64 {
        let [a, b, _, d] = quad_corners(quad);
        ((b[0] - a[0]) * (d[1] - a[1]) - (b[1] - a[1]) * (d[0] - a[0])).abs()
    }

    /// The straight pieces of the sheet's stroked paths, in order.
    fn strokes(sheet: &Sheet) -> Vec<[[f64; 2]; 2]> {
        sheet
            .paths
            .iter()
            .filter(|path| path.stroke.is_some())
            .flat_map(|path| &path.subpaths)
            .flat_map(|subpath| &subpath.segments)
            .map(|segment| match segment {
                Segment::Line(a, b) => [*a, *b],
                Segment::Cubic(a, _, _, d) => [*a, *d],
            })
            .collect()
    }

    /// Twice the area the sheet's filled paths cover, each closed subpath a
    /// polygon.
    fn filled_area(sheet: &Sheet) -> f64 {
        sheet
            .paths
            .iter()
            .filter(|path| path.fill.is_some())
            .flat_map(|path| &path.subpaths)
            .map(|subpath| {
                subpath
                    .segments
                    .iter()
                    .map(|segment| match segment {
                        Segment::Line(a, b) | Segment::Cubic(a, _, _, b) => {
                            a[0] * b[1] - b[0] * a[1]
                        }
                    })
                    .sum::<f64>()
                    .abs()
                    / 2.0
            })
            .sum()
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const WHITE: [u8; 4] = [255, 255, 255, 255];
    /// A quad 40 by 20 standing upright with its lower left corner at (20, 30).
    const QUAD: [[f32; 2]; 4] = [[20.0, 30.0], [60.0, 30.0], [60.0, 50.0], [20.0, 50.0]];

    /// A pixel as the stream holds it: blue, green, red, alpha.
    fn bgra([r, g, b, a]: [u8; 4]) -> [u8; 4] {
        [b, g, r, a]
    }

    /// A picture `width` pixels wide on the quad `corners` (lower left, lower
    /// right, upper right, upper left), whole and opaque, its pixels given
    /// from the top row.
    fn picture(pixels: &[[u8; 4]], width: u32, corners: [[f32; 2]; 4]) -> PlotImage {
        let corners = corners.map(|[x, y]| [x, y, 0.0]);
        let vertex = |corner: usize, uv: [f32; 2]| ImageQuadVertex {
            pos: corners[corner],
            uv,
            pos_low: [0.0; 3],
        };
        PlotImage {
            image: ImageModel {
                render_instance: None,
                entity: None,
                file_path: String::new(),
                pixels: std::sync::Arc::new(pixels.concat()),
                width,
                height: pixels.len() as u32 / width,
                opacity: 1.0,
                corners,
                corners_low: [[0.0; 3]; 4],
                draw_depth: 0.4,
                backdrop: false,
                verts: vec![
                    vertex(0, [0.0, 1.0]),
                    vertex(1, [1.0, 1.0]),
                    vertex(2, [1.0, 0.0]),
                    vertex(0, [0.0, 1.0]),
                    vertex(2, [1.0, 0.0]),
                    vertex(3, [0.0, 0.0]),
                ],
                pixelated: true,
                use_alpha: true,
                cuts: Vec::new(),
                turned_cuts: Vec::new(),
                atlas: None,
            },
            clips: Vec::new(),
            raster_fade: 0,
            region_adjustments: None,
            underlay_page: None,
        }
    }

    fn pictures(list: Vec<PlotImage>) -> PlotContent {
        PlotContent {
            images: list,
            ..Default::default()
        }
    }

    /// A raster image of a sheet's stream.
    struct StreamImage {
        cols: usize,
        rows: usize,
        /// Its lower left and upper right corners on the sheet, millimetres.
        low: [f64; 2],
        high: [f64; 2],
        /// Four bytes a pixel (blue, green, red, alpha), rows from the top.
        pixels: Vec<u8>,
    }

    impl StreamImage {
        /// The pixel that covers a point of the sheet.
        fn at(&self, mm: [f64; 2]) -> [u8; 4] {
            let across = (mm[0] - self.low[0]) / (self.high[0] - self.low[0]);
            let down = (self.high[1] - mm[1]) / (self.high[1] - self.low[1]);
            let col = ((across * self.cols as f64) as usize).min(self.cols - 1);
            let row = ((down * self.rows as f64) as usize).min(self.rows - 1);
            let k = (row * self.cols + col) * 4;
            [
                self.pixels[k],
                self.pixels[k + 1],
                self.pixels[k + 2],
                self.pixels[k + 3],
            ]
        }
    }

    /// The raster images of the page's stream. The stream is walked opcode
    /// by opcode, since an image's corners are given from the current point
    /// like every other coordinate.
    fn stream_images(page: &PlotPage) -> Vec<StreamImage> {
        let bytes = build_dwf(
            &[DwfSheet {
                name: "Model",
                page,
            }],
            None,
        )
        .expect("builds");
        let files = unzip(&bytes);
        let stream = files
            .iter()
            .find(|(name, _)| name.ends_with(".w2d"))
            .map(|(_, data)| data.as_slice())
            .expect("a graphics stream");
        let short = |i: usize| i16::from_le_bytes([stream[i], stream[i + 1]]) as i64;
        let long = |i: usize| i32::from_le_bytes(stream[i..i + 4].try_into().unwrap()) as i64;
        let word = |i: usize| u16::from_le_bytes([stream[i], stream[i + 1]]) as usize;
        let mut at = [0i64; 2];
        let mut images = Vec::new();
        let mut i = 0;
        while i < stream.len() {
            match stream[i] {
                b' ' | b'\t' | b'\r' | b'\n' | b'V' | b'v' => i += 1,
                b'(' => {
                    // To the bracket that closes it, quoted text aside.
                    let (mut depth, mut quoted) = (0, false);
                    loop {
                        let c = stream[i];
                        i += 1;
                        match c {
                            b'\'' => quoted = !quoted,
                            b'(' if !quoted => depth += 1,
                            b')' if !quoted => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                }
                0x03 | 0x17 => i += 5,
                b'O' => {
                    at = [long(i + 1), long(i + 5)];
                    i += 9;
                }
                op @ (0x10 | 0x14 | b'p' | b't') => {
                    i += 1;
                    let mut count = stream[i] as usize;
                    i += 1;
                    if count == 0 {
                        count = 256 + word(i);
                        i += 2;
                    }
                    for _ in 0..count {
                        if matches!(op, b'p' | b't') {
                            at = [at[0] + long(i), at[1] + long(i + 4)];
                            i += 8;
                        } else {
                            at = [at[0] + short(i), at[1] + short(i + 2)];
                            i += 4;
                        }
                    }
                }
                // The writer's font: a mask and its four fields.
                0x06 => i += 11,
                b'x' => {
                    at = [at[0] + long(i + 1), at[1] + long(i + 5)];
                    i += 9;
                    if stream[i] == b'{' {
                        i += 5 + 2 * long(i + 1) as usize + 1;
                    } else {
                        i += 1;
                        while stream[i] != b'\'' {
                            i += 1;
                        }
                        i += 1;
                    }
                }
                b'{' => {
                    let size = long(i + 1) as usize;
                    let body = i + 5;
                    if word(body) == 0x0007 {
                        let (cols, rows) = (word(body + 2), word(body + 4));
                        let low = [at[0] + long(body + 6), at[1] + long(body + 10)];
                        let high = [low[0] + long(body + 14), low[1] + long(body + 18)];
                        let length = long(body + 26) as usize;
                        assert_eq!(length, cols * rows * 4, "four bytes a pixel");
                        assert_eq!(size, 2 + 28 + length + 1, "the size of the block");
                        assert_eq!(stream[body + 30 + length], b'}', "the block closes");
                        images.push(StreamImage {
                            cols,
                            rows,
                            low: low.map(|v| v as f64 / UNITS_PER_MM),
                            high: high.map(|v| v as f64 / UNITS_PER_MM),
                            pixels: stream[body + 30..body + 30 + length].to_vec(),
                        });
                        // The current point ends on the image's far corner.
                        at = high;
                    }
                    i += 5 + size;
                }
                other => panic!("an opcode the walk does not know: {other:#04x} at {i}"),
            }
        }
        images
    }

    fn near(a: [f64; 2], b: [f64; 2], tolerance: f64) -> bool {
        (a[0] - b[0]).abs() <= tolerance && (a[1] - b[1]).abs() <= tolerance
    }

    fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a zip");
        (0..archive.len())
            .map(|index| {
                let mut file = archive.by_index(index).expect("an entry");
                let mut data = Vec::new();
                file.read_to_end(&mut data).expect("inflates");
                (file.name().expect("an entry name").to_string(), data)
            })
            .collect()
    }

    #[test]
    fn a_dwf_export_removes_the_temporary_file_of_a_stopped_export() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("plan.dwf");
        let stopped = crate::io::stopped_save_temp(&path);

        export_dwf(&page(PlotContent::default(), 297.0, 210.0), "Model", &path).unwrap();

        assert!(path.exists());
        assert!(!stopped.exists());
    }

    #[test]
    fn an_empty_page_is_a_dwf_6_package_with_one_sheet() {
        let empty = page(PlotContent::default(), 297.0, 210.0);
        let bytes = build_dwf(
            &[DwfSheet {
                name: "Model",
                page: &empty,
            }],
            None,
        )
        .expect("builds");

        assert!(bytes.starts_with(b"(DWF V06.00)"), "the package tag");
        let files = unzip(&bytes);
        let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names[0], "manifest.xml", "{names:?}");
        assert_eq!(
            names
                .iter()
                .filter(|name| name.ends_with("descriptor.xml"))
                .count(),
            1,
            "{names:?}"
        );
        let stream = files
            .iter()
            .find(|(name, _)| name.ends_with(".w2d"))
            .map(|(_, data)| data)
            .expect("a graphics stream");
        assert!(stream.starts_with(b"(W2D V06.00)"));
        assert!(stream.ends_with(b"(EndOfDWF)"));
        assert_eq!(reader::sheet_names(&bytes), Some(vec!["Model".to_string()]));
    }

    #[test]
    fn the_zip_counts_its_offsets_from_the_start_of_the_file() {
        let empty = page(PlotContent::default(), 297.0, 210.0);
        let bytes = build_dwf(
            &[DwfSheet {
                name: "Model",
                page: &empty,
            }],
            None,
        )
        .expect("builds");

        // The end record names where the directory starts, and the
        // directory where its first file does: right after the tag.
        let end = bytes
            .windows(4)
            .rposition(|window| window == b"PK\x05\x06")
            .expect("the zip's end record");
        let offset = |at: usize| {
            u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes")) as usize
        };
        let directory = offset(end + 16);
        assert_eq!(&bytes[directory..directory + 4], b"PK\x01\x02");
        assert_eq!(offset(directory + 42), 12);
        assert_eq!(&bytes[12..16], b"PK\x03\x04");
    }

    #[test]
    fn the_sheet_reads_back_at_its_paper_size() {
        let sheet = read(&page(PlotContent::default(), 297.0, 210.0));

        let [x0, y0, x1, y1] = sheet.rect;
        assert!(near([x0, y0], [0.0, 0.0], UNIT_MM), "{:?}", sheet.rect);
        assert!(near([x1, y1], [297.0, 210.0], UNIT_MM), "{:?}", sheet.rect);
    }

    #[test]
    fn the_descriptor_names_the_paper_and_the_scale_to_it() {
        let empty = page(PlotContent::default(), 420.0, 297.0);
        let bytes = build_dwf(
            &[DwfSheet {
                name: "A3 <plan>",
                page: &empty,
            }],
            None,
        )
        .expect("builds");

        let files = unzip(&bytes);
        let descriptor = files
            .iter()
            .find(|(name, _)| name.ends_with("descriptor.xml"))
            .map(|(_, data)| String::from_utf8(data.clone()).expect("utf-8"))
            .expect("a descriptor");
        let xml = roxmltree::Document::parse(&descriptor).expect("well-formed descriptor");
        let page_node = xml.root_element();
        assert_eq!(page_node.attribute("name"), Some("A3 <plan>"));
        let paper = xml
            .descendants()
            .find(|node| node.tag_name().name() == "Paper")
            .expect("a Paper element");
        assert_eq!(paper.attribute("units"), Some("mm"));
        assert_eq!(paper.attribute("width"), Some("420"));
        assert_eq!(paper.attribute("height"), Some("297"));
        let graphics = xml
            .descendants()
            .find(|node| node.tag_name().name() == "GraphicResource")
            .expect("a graphics resource");
        let transform: Vec<f64> = graphics
            .attribute("transform")
            .expect("a transform")
            .split_whitespace()
            .map(|value| value.parse().expect("a number"))
            .collect();
        assert_eq!(transform.len(), 16);
        assert!((transform[0] - UNIT_MM).abs() < 1e-12, "{transform:?}");
        assert!((transform[5] - UNIT_MM).abs() < 1e-12, "{transform:?}");
        let manifest = files
            .iter()
            .find(|(name, _)| name == "manifest.xml")
            .map(|(_, data)| String::from_utf8(data.clone()).expect("utf-8"))
            .expect("a manifest");
        roxmltree::Document::parse(&manifest).expect("well-formed manifest");
    }

    #[test]
    fn a_wire_reads_back_where_it_was_drawn_in_its_colour() {
        let content = wires(vec![wire(
            vec![[10.0, 20.0, 0.0], [110.0, 20.0, 0.0], [110.0, 70.0, 0.0]],
            [1.0, 0.0, 0.0, 1.0],
        )]);

        let sheet = read(&page(content, 297.0, 210.0));

        let lines = strokes(&sheet);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(near(lines[0][0], [10.0, 20.0], UNIT_MM), "{lines:?}");
        assert!(near(lines[0][1], [110.0, 20.0], UNIT_MM), "{lines:?}");
        assert!(near(lines[1][1], [110.0, 70.0], UNIT_MM), "{lines:?}");
        assert_eq!(
            sheet.paths[0].stroke.map(|stroke| stroke.0),
            Some([255, 0, 0])
        );
    }

    #[test]
    fn a_plot_scale_reads_back_in_drawing_units() {
        // Half a millimetre of paper for each drawing unit.
        let content = wires(vec![wire(
            vec![[0.0, 0.0, 0.0], [100.0, 40.0, 0.0]],
            [0.0, 0.0, 0.0, 1.0],
        )]);
        let mut scaled = page(content, 297.0, 210.0);
        scaled.scale = 0.5;

        let sheet = read(&scaled);

        let lines = strokes(&sheet);
        assert!(near(lines[0][1], [100.0, 40.0], 2.0 * UNIT_MM), "{lines:?}");
        assert!(
            near(
                [sheet.rect[2], sheet.rect[3]],
                [594.0, 420.0],
                2.0 * UNIT_MM
            ),
            "{:?}",
            sheet.rect
        );
    }

    #[test]
    fn a_pen_up_starts_a_new_stroke() {
        let content = wires(vec![wire(
            vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [f32::NAN, f32::NAN, f32::NAN],
                [50.0, 5.0, 0.0],
                [60.0, 5.0, 0.0],
            ],
            [0.0, 0.0, 0.0, 1.0],
        )]);

        let sheet = read(&page(content, 297.0, 210.0));

        let lines = strokes(&sheet);
        assert_eq!(lines.len(), 2, "no stroke joins the two runs: {lines:?}");
        assert!(near(lines[1][0], [50.0, 5.0], UNIT_MM), "{lines:?}");
    }

    #[test]
    fn a_lineweight_reads_back_in_millimetres() {
        let mut thick = wire(
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            [0.0, 0.0, 0.0, 1.0],
        );
        // 96 px to the inch: 0.5 mm.
        thick.line_weight_px = 0.5 * 96.0 / 25.4;

        let sheet = read(&page(wires(vec![thick]), 297.0, 210.0));

        let width = sheet.paths[0].stroke.expect("a stroke").1;
        assert!((width - 0.5).abs() <= UNIT_MM, "{width}");
    }

    #[test]
    fn a_white_wire_plots_black_as_on_paper() {
        let content = wires(vec![wire(
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            [1.0, 1.0, 1.0, 1.0],
        )]);

        let sheet = read(&page(content, 297.0, 210.0));

        assert_eq!(
            sheet.paths[0].stroke.map(|stroke| stroke.0),
            Some([0, 0, 0])
        );
    }

    #[test]
    fn a_wire_drawn_on_top_comes_later_in_the_stream() {
        let red = wire(
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            [1.0, 0.0, 0.0, 1.0],
        );
        let blue = wire(
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
            [0.0, 0.0, 1.0, 1.0],
        );
        let content = PlotContent {
            wires: std::sync::Arc::new(vec![
                PlotWire {
                    wire: red,
                    draw_depth: 0.8,
                },
                PlotWire {
                    wire: blue,
                    draw_depth: 0.2,
                },
            ]),
            ..Default::default()
        };

        let sheet = read(&page(content, 297.0, 210.0));

        let colors: Vec<[u8; 3]> = sheet
            .paths
            .iter()
            .filter_map(|path| path.stroke.map(|stroke| stroke.0))
            .collect();
        assert_eq!(colors, vec![[0, 0, 255], [255, 0, 0]]);
    }

    #[test]
    fn a_filled_triangle_reads_back_filled() {
        let mut fill = WireModel::default();
        fill.color = [0.0, 0.0, 1.0, 1.0];
        fill.fill_tris = vec![[5.0, 5.0, 0.0], [25.0, 5.0, 0.0], [5.0, 15.0, 0.0]];

        let sheet = read(&page(wires(vec![fill]), 297.0, 210.0));

        let filled: Vec<_> = sheet
            .paths
            .iter()
            .filter(|path| path.fill.is_some())
            .collect();
        assert_eq!(filled.len(), 1);
        assert_eq!(filled[0].fill, Some([0, 0, 255]));
        assert!(
            (filled_area(&sheet) - 100.0).abs() < 1.0,
            "{}",
            filled_area(&sheet)
        );
    }

    /// A face of a shaded view keeps the tones of its light, whatever a plot style makes of
    /// the colour of its object.
    #[test]
    fn a_plot_style_leaves_the_faces_of_a_shaded_view_alone() {
        let mut black = PlotStyleTable::identity("black.ctb");
        black.aci_entries[5].color = Some([0; 3]);
        for (of_a_view, color) in [(true, [51, 102, 204]), (false, [0; 3])] {
            let mut face = WireModel::default();
            face.color = [0.2, 0.4, 0.8, 1.0];
            face.fill_tris = vec![[5.0, 5.0, 0.0], [25.0, 5.0, 0.0], [5.0, 15.0, 0.0]];
            (face.aci, face.fill_is_3d) = (5, of_a_view);
            let mut page = page(wires(vec![face]), 297.0, 210.0);
            page.plot_style = Some(black.clone());
            let filled: Vec<_> = read(&page).paths.iter().filter_map(|path| path.fill).collect();
            assert_eq!(filled, [color]);
        }
    }

    #[test]
    fn a_solid_hatch_reads_back_as_its_area() {
        let content = PlotContent {
            hatches: vec![square_hatch(
                HatchPattern::Solid,
                "SOLID",
                [1.0, 1.0, 0.0, 1.0],
            )],
            ..Default::default()
        };

        let sheet = read(&page(content, 297.0, 210.0));

        assert!(
            (filled_area(&sheet) - 400.0).abs() < 1.0,
            "{}",
            filled_area(&sheet)
        );
        assert!(sheet
            .paths
            .iter()
            .all(|path| path.fill == Some([255, 255, 0])));
    }

    /// A gradient page: red to white over a square at 30°, for colour 1.
    fn gradient_page(kind: GradientKind, invert: bool) -> PlotPage {
        let pattern = HatchPattern::Gradient {
            angle_deg: 30.0,
            color2: [1.0; 4],
            kind,
            invert,
            shift: 0.4,
            frame: None,
        };
        let mut hatch = square_hatch(pattern, "GRADIENT", [1.0, 0.0, 0.0, 1.0]);
        hatch.aci = 1;
        page(PlotContent { hatches: vec![hatch], ..Default::default() }, 297.0, 210.0)
    }

    /// The colour the sheet shows at a point: that of the last fill over it.
    fn shown_at(sheet: &Sheet, [x, y]: [f64; 2]) -> Option<[u8; 3]> {
        let covers = |subpaths: &[SubPath]| {
            subpaths.iter().any(|triangle| {
                let sides = triangle.segments.iter().map(|segment| match segment {
                    Segment::Line(a, b) | Segment::Cubic(a, _, _, b) => {
                        (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])
                    }
                });
                let sides: Vec<f64> = sides.collect();
                sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0)
            })
        };
        let mut drawn = sheet.paths.iter().rev().filter(|path| path.fill.is_some());
        drawn.find(|path| covers(&path.subpaths))?.fill
    }

    /// Every gradient shape is drawn between its own two colours, as on the
    /// screen: its white stays white and a colour-dependent table leaves it
    /// alone.
    #[test]
    fn a_gradient_reads_back_in_its_shades() {
        let mut table = PlotStyleTable::identity("Grey.ctb");
        table.aci_entries[1].color = Some([90; 3]);
        for (kind, invert) in GradientKind::CHOICES {
            let mut page = gradient_page(kind, invert);
            page.plot_style = Some(table.clone());
            let sheet = read(&page);
            let frame = page.content.hatches[0].gradient_box(30.0).unwrap();
            for (x, y) in (0..81).map(|k| (21.0 + 2.25 * (k % 9) as f64, 21.0 + 2.25 * (k / 9) as f64)) {
                let [u, w] = frame.along([x, y]);
                let light = (frame.mix(kind, invert, 0.4, u, w) * 255.0) as i32;
                let [r, g, b] = shown_at(&sheet, [x, y]).expect("the fill covers the point");
                assert!(
                    r == 255 && g == b && (g as i32 - light).abs() <= 5,
                    "{kind:?} {invert} at ({x}, {y}): {:?}, not {light}",
                    [r, g, b]
                );
            }
        }
    }

    /// A named plot style with a colour paints the whole fill in it.
    #[test]
    fn a_named_plot_style_colours_the_whole_gradient() {
        let mut page = gradient_page(GradientKind::Linear, false);
        let mut table = PlotStyleTable::identity("Grey.stb");
        table.is_stb = true;
        let mut normal = table.aci_entries[1].clone();
        normal.color = Some([90; 3]);
        table.named_entries.insert("Normal".to_string(), normal);
        page.plot_style = Some(table);
        let sheet = read(&page);
        assert!(!sheet.paths.is_empty());
        assert!(sheet.paths.iter().all(|path| path.fill == Some([90; 3])));
    }

    #[test]
    fn a_wipeout_reads_back_white() {
        let content = PlotContent {
            wipeouts: vec![square_hatch(
                HatchPattern::Solid,
                "WIPEOUT_FILL",
                [0.2, 0.2, 0.2, 1.0],
            )],
            ..Default::default()
        };

        let sheet = read(&page(content, 297.0, 210.0));

        assert!(
            (filled_area(&sheet) - 400.0).abs() < 1.0,
            "{}",
            filled_area(&sheet)
        );
        assert!(sheet
            .paths
            .iter()
            .all(|path| path.fill == Some([255, 255, 255])));
    }

    #[test]
    fn a_pattern_hatch_reads_back_as_its_lines() {
        // Horizontal lines 5 apart across a square from 20 to 40.
        let pattern = HatchPattern::Pattern(vec![PatFamily {
            angle_deg: 0.0,
            x0: 0.0,
            y0: 0.0,
            dx: 0.0,
            dy: 5.0,
            dashes: Vec::new(),
        }]);
        let content = PlotContent {
            hatches: vec![square_hatch(pattern, "LINES", [0.0, 1.0, 0.0, 1.0])],
            ..Default::default()
        };

        let sheet = read(&page(content, 297.0, 210.0));

        let lines = strokes(&sheet);
        assert!(lines.len() >= 3, "{lines:?}");
        for [a, b] in &lines {
            assert!((a[1] - b[1]).abs() <= UNIT_MM, "a level line: {a:?} {b:?}");
            assert!((a[0] - b[0]).abs() > 19.0, "across the square: {a:?} {b:?}");
        }
        assert_eq!(filled_area(&sheet), 0.0, "no fill for a pattern");
    }

    #[test]
    fn text_reads_back_with_its_font_height_and_rotation() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let content = wires(vec![run("ROOM 12", [20.0, 30.0], 5.0, quarter, "Arial")]);

        let sheet = read(&page(content, 297.0, 210.0));

        assert_eq!(sheet.texts.len(), 1);
        let text = &sheet.texts[0];
        assert_eq!(text.text, "ROOM 12");
        assert!(
            near(text.origin, [20.0, 30.0], UNIT_MM),
            "{:?}",
            text.origin
        );
        assert!((text.height - 5.0).abs() < 0.02, "{}", text.height);
        assert!(
            (text.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-3,
            "{}",
            text.rotation
        );
        assert_eq!(text.font, "Arial");
        assert_eq!(text.color, [0, 0, 255]);
    }

    #[test]
    fn text_beyond_ascii_reads_back() {
        let content = wires(vec![
            run("Ñandú ø 25 — «sala»", [20.0, 30.0], 5.0, 0.0, "Arial"),
            run("it's 3\\4", [20.0, 50.0], 5.0, 0.0, "Arial"),
        ]);

        let sheet = read(&page(content, 297.0, 210.0));

        let texts: Vec<&str> = sheet.texts.iter().map(|text| text.text.as_str()).collect();
        assert_eq!(texts, vec!["Ñandú ø 25 — «sala»", "it's 3\\4"]);
    }

    #[test]
    fn text_beyond_ascii_goes_between_braces() {
        let content = wires(vec![run("Ñandú", [20.0, 30.0], 5.0, 0.0, "Arial")]);
        let written = page(content, 297.0, 210.0);

        let bytes = build_dwf(
            &[DwfSheet {
                name: "Model",
                page: &written,
            }],
            None,
        )
        .expect("builds");

        let files = unzip(&bytes);
        let stream = files
            .iter()
            .find(|(name, _)| name.ends_with(".w2d"))
            .map(|(_, data)| data)
            .expect("a graphics stream");
        // A brace, the count of characters in 32 bits, the UTF-16 units, a brace.
        let mut string = vec![b'{'];
        string.extend_from_slice(&5i32.to_le_bytes());
        for unit in "Ñandú".encode_utf16() {
            string.extend_from_slice(&unit.to_le_bytes());
        }
        string.push(b'}');
        assert!(
            stream
                .windows(string.len())
                .any(|window| window == string.as_slice()),
            "the string in the stream's binary form"
        );
    }

    #[test]
    fn text_in_a_font_of_pen_strokes_goes_out_as_its_strokes() {
        use crate::scene::text::glyph_to_world::{self, QuadBasis};

        let (mut text, glyphs) = pen_text("A");
        text.line_weight_px = 2.0;
        let text_px = text.line_weight_px;
        // Every piece of the glyph's strokes, where its quad places it.
        let quad = glyph_to_world::wire_quads(&text).next().expect("a glyph");
        let glyph = glyphs
            .glyph(glyph_to_world::quad_uv_key(quad))
            .expect("the glyph of the quad");
        assert!(glyph.fill_tris.is_empty(), "a glyph of pen strokes");
        let basis = QuadBasis::of(quad, glyph).expect("a quad with a size");
        let expected: Vec<[[f64; 2]; 2]> = glyph
            .strokes
            .iter()
            .flat_map(|stroke| stroke.windows(2))
            .map(|piece| [basis.world(&piece[0]), basis.world(&piece[1])])
            .collect();
        assert!(expected.len() >= 3, "{expected:?}");
        let pen_mm = f64::from(text_px) * PX_TO_MM;

        let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

        assert!(sheet.texts.is_empty(), "{:?}", sheet.texts);
        let drawn = strokes(&sheet);
        assert_eq!(drawn.len(), expected.len(), "{drawn:?}");
        for (got, want) in drawn.iter().zip(&expected) {
            assert!(
                near(got[0], want[0], UNIT_MM) && near(got[1], want[1], UNIT_MM),
                "{got:?} for {want:?}"
            );
        }
        for path in &sheet.paths {
            let (color, width) = path.stroke.expect("a stroke");
            assert_eq!(color, [0, 0, 255]);
            assert!(
                (width - pen_mm).abs() <= UNIT_MM,
                "{width} for a pen of {pen_mm}"
            );
            assert!(path.fill.is_none());
        }
    }

    #[test]
    fn text_whose_glyphs_the_atlas_does_not_know_stays_text() {
        let (mut text, glyphs) = pen_text("A");
        for vertex in &mut text.text_verts {
            vertex.uv = [-1.0, -1.0];
        }

        let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

        let texts: Vec<&str> = sheet.texts.iter().map(|text| text.text.as_str()).collect();
        assert_eq!(texts, vec!["A"]);
        assert!(sheet.paths.is_empty(), "{:?}", sheet.paths);
    }

    #[test]
    fn a_filled_glyph_stays_text_until_outlines_are_asked_for() {
        let (text, mut glyphs) = pen_text("A");
        glyphs.table.values_mut().for_each(fill_half);
        let half_quad = quad_area(&text.text_verts[..4]) / 2.0;
        let mut written = page(wires(vec![text]), 297.0, 210.0);

        let as_text = read_with(&written, &glyphs);
        written.options.text_as_outlines = true;
        let as_outlines = read_with(&written, &glyphs);

        let texts: Vec<&str> = as_text
            .texts
            .iter()
            .map(|text| text.text.as_str())
            .collect();
        assert_eq!(texts, vec!["A"]);
        assert!(as_text.paths.is_empty(), "{:?}", as_text.paths);

        assert!(as_outlines.texts.is_empty(), "{:?}", as_outlines.texts);
        assert!(
            strokes(&as_outlines).is_empty(),
            "a filled glyph has no pen"
        );
        let area = filled_area(&as_outlines);
        assert!(
            (area - half_quad).abs() < half_quad * 0.01,
            "{area} of {half_quad}"
        );
        assert!(as_outlines
            .paths
            .iter()
            .all(|path| path.fill == Some([0, 0, 255])));
    }

    #[test]
    fn a_wire_of_pen_and_filled_glyphs_goes_out_drawn() {
        let (text, mut glyphs) = pen_text("AB");
        glyphs
            .table
            .values_mut()
            .filter(|glyph| glyph.ch == 'B')
            .for_each(fill_half);
        let half_quad = quad_area(&text.text_verts[4..8]) / 2.0;

        let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

        assert!(sheet.texts.is_empty(), "{:?}", sheet.texts);
        assert!(!strokes(&sheet).is_empty(), "the strokes of the A");
        let area = filled_area(&sheet);
        assert!(
            (area - half_quad).abs() < half_quad * 0.01,
            "{area} of {half_quad}"
        );
    }

    #[test]
    fn an_underline_goes_out_as_a_filled_bar() {
        use crate::scene::text::glyph_to_world;

        // Under text that is drawn, and under text that stays text.
        for filled in [false, true] {
            let (text, mut glyphs) = pen_text(r"\LG\l");
            if filled {
                glyphs.table.values_mut().for_each(fill_half);
            }
            let bar = glyph_to_world::wire_quads(&text)
                .find(|quad| glyph_to_world::quad_uv_key(quad) == glyphs.solid_key)
                .expect("the bar of the underline");
            let bar_area = quad_area(bar);
            let [low, _, high, _] = quad_corners(bar);
            // Each edge may move half a graphics unit.
            let slack = ((high[0] - low[0]) + (high[1] - low[1])) * UNIT_MM;

            let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

            assert_eq!(sheet.texts.len(), usize::from(filled));
            let area = filled_area(&sheet);
            assert!(
                (area - bar_area).abs() <= slack,
                "{area} of {bar_area}, filled glyphs: {filled}"
            );
            let bar_path = sheet
                .paths
                .iter()
                .find(|path| path.fill.is_some())
                .expect("a filled path");
            for segment in &bar_path.subpaths[0].segments {
                let (Segment::Line(a, _) | Segment::Cubic(a, _, _, _)) = segment;
                assert!(
                    a[0] >= low[0] - UNIT_MM
                        && a[0] <= high[0] + UNIT_MM
                        && a[1] >= low[1] - UNIT_MM
                        && a[1] <= high[1] + UNIT_MM,
                    "{a:?} outside the bar {low:?} {high:?}"
                );
            }
        }
    }

    #[test]
    fn a_pen_font_text_turns_with_the_page_and_keeps_its_pen() {
        use crate::scene::text::glyph_to_world::{self, QuadBasis};

        let (mut text, glyphs) = pen_text("A");
        text.line_weight_px = 2.0;
        let text_px = text.line_weight_px;
        let quad = glyph_to_world::wire_quads(&text).next().expect("a glyph");
        let glyph = glyphs
            .glyph(glyph_to_world::quad_uv_key(quad))
            .expect("the glyph of the quad");
        let basis = QuadBasis::of(quad, glyph).expect("a quad with a size");
        let first = basis.world(&glyph.strokes[0][0]);
        let pen_mm = f64::from(text_px) * PX_TO_MM;
        let mut written = page(wires(vec![text]), 297.0, 210.0);
        written.scale = 0.5;
        written.rotation_deg = 90;

        let sheet = read_with(&written, &glyphs);

        // The sheet reads back in drawing units: a quarter turn about the
        // origin, then the paper's width (594 at this scale) to the right.
        let turned = [594.0 - first[1], first[0]];
        let drawn = strokes(&sheet);
        assert!(
            near(drawn[0][0], turned, 2.0 * UNIT_MM),
            "{:?} for {turned:?}",
            drawn[0][0]
        );
        // The pen is the text's own on paper: at half the scale it is twice as
        // wide in the drawing units the sheet reads back in.
        let width = 0.5 * sheet.paths[0].stroke.expect("a stroke").1;
        assert!(
            (width - pen_mm).abs() <= 2.0 * UNIT_MM,
            "{width} for a pen of {pen_mm}"
        );
    }

    #[test]
    fn a_filled_glyph_stays_text_when_its_run_turns_with_it() {
        let (text, mut glyphs) = laid_out("A", 0.5, 1.0, 0.0);
        glyphs.table.values_mut().for_each(fill_half);

        let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

        assert_eq!(sheet.texts.len(), 1, "{:?}", sheet.texts);
        assert!(
            (sheet.texts[0].rotation - 0.5).abs() < 1e-3,
            "{}",
            sheet.texts[0].rotation
        );
        assert!(sheet.paths.is_empty(), "{:?}", sheet.paths);
    }

    #[test]
    fn a_filled_glyph_a_run_cannot_place_goes_out_as_outlines() {
        // A run carries a font, a height and a rotation. It does not carry a
        // width factor or an oblique angle, a glyph seen from the side, a
        // mirrored one, or a baseline other than its own.
        let narrow = laid_out("A", 0.0, 0.5, 0.0);
        let slanted = laid_out("A", 0.0, 1.0, 0.35);
        let mut tilted = laid_out("A", 0.0, 1.0, 0.0);
        for vertex in &mut tilted.0.text_verts {
            let (dx, dy) = (vertex.pos[0] - 20.0, vertex.pos[1] - 20.0);
            vertex.pos[0] = 20.0 + dx + 0.5 * dy;
            vertex.pos[1] = 20.0 + 0.5 * dy;
        }
        let mut mirrored = laid_out("A", 0.0, 1.0, 0.0);
        for vertex in &mut mirrored.0.text_verts {
            vertex.pos[0] = 40.0 - vertex.pos[0];
        }
        let mut astray = laid_out("A", 0.0, 1.0, 0.0);
        astray.0.searchable_text[0].rotation = 0.5;

        for (case, (text, mut glyphs)) in [
            ("a width factor", narrow),
            ("an oblique angle", slanted),
            ("seen from the side", tilted),
            ("mirrored", mirrored),
            ("off its run's baseline", astray),
        ] {
            glyphs.table.values_mut().for_each(fill_half);

            let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

            assert!(sheet.texts.is_empty(), "{case}: {:?}", sheet.texts);
            assert!(filled_area(&sheet) > 1.0, "{case}: nothing is drawn");
        }
    }

    /// A text a face hides in part comes with the letters that show and an outline of
    /// that part: its run would write the others too.
    #[test]
    fn a_text_cut_in_a_plot_goes_out_as_the_glyphs_it_has_left() {
        let around = [[0.0, 0.0], [200.0, 0.0], [200.0, 200.0], [0.0, 200.0]];
        for (written, texts) in [("A", 1), ("AB", 0)] {
            let (mut text, mut glyphs) = laid_out("A", 0.0, 1.0, 0.0);
            glyphs.table.values_mut().for_each(fill_half);
            text.searchable_text[0].text = written.into();
            text.plot_clip = Some(around.to_vec().into());

            let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

            assert_eq!(sheet.texts.len(), texts, "{written}: {:?}", sheet.texts);
            assert_eq!(filled_area(&sheet) > 1.0, texts == 0, "{written}");
        }
        // However many points the outline has.
        let turn = |i: usize| (i as f64 * std::f64::consts::TAU / 30_000.0).sin_cos();
        let round: Vec<[f64; 2]> = (0..30_000).map(turn).map(|(y, x)| [x, y]).collect();
        assert!(shows_at(&round, [0.5, -0.5]) && !shows_at(&round, [0.8, -0.8]));
    }

    #[test]
    fn filled_glyphs_without_a_run_are_drawn() {
        let (mut text, mut glyphs) = laid_out("A", 0.0, 1.0, 0.0);
        text.searchable_text.clear();
        glyphs.table.values_mut().for_each(fill_half);

        let sheet = read_with(&page(wires(vec![text]), 297.0, 210.0), &glyphs);

        assert!(sheet.texts.is_empty(), "{:?}", sheet.texts);
        assert!(filled_area(&sheet) > 1.0, "nothing is drawn");
    }

    #[test]
    fn an_upright_image_goes_out_as_its_own_pixels_between_its_corners() {
        let content = pictures(vec![picture(&[RED, GREEN, BLUE, WHITE], 2, QUAD)]);

        let images = stream_images(&page(content, 297.0, 210.0));

        assert_eq!(images.len(), 1);
        let image = &images[0];
        assert_eq!((image.cols, image.rows), (2, 2));
        assert!(
            near(image.low, [20.0, 30.0], UNIT_MM) && near(image.high, [60.0, 50.0], UNIT_MM),
            "{:?} {:?}",
            image.low,
            image.high
        );
        assert_eq!(image.pixels, [RED, GREEN, BLUE, WHITE].map(bgra).concat());
    }

    #[test]
    fn a_turned_image_keeps_each_pixel_where_its_quad_puts_it() {
        // Turned a quarter: the picture's left side lies along the bottom,
        // its top along the left.
        let turned = [[60.0, 30.0], [60.0, 70.0], [20.0, 70.0], [20.0, 30.0]];
        let content = pictures(vec![picture(&[RED, GREEN, BLUE, WHITE], 2, turned)]);

        let images = stream_images(&page(content, 297.0, 210.0));

        assert_eq!(images.len(), 1);
        let image = &images[0];
        assert!(
            near(image.low, [20.0, 30.0], 0.2) && near(image.high, [60.0, 70.0], 0.2),
            "{:?} {:?}",
            image.low,
            image.high
        );
        assert_eq!(image.at([30.0, 40.0]), bgra(RED));
        assert_eq!(image.at([30.0, 60.0]), bgra(GREEN));
        assert_eq!(image.at([50.0, 40.0]), bgra(BLUE));
        assert_eq!(image.at([50.0, 60.0]), bgra(WHITE));
    }

    #[test]
    fn an_image_on_its_corner_is_clear_around_its_quad() {
        // A square of 40 across its diagonals, about (100, 100).
        let diamond = [[100.0, 80.0], [120.0, 100.0], [100.0, 120.0], [80.0, 100.0]];
        let content = pictures(vec![picture(&[RED; 4], 2, diamond)]);

        let images = stream_images(&page(content, 297.0, 210.0));

        assert_eq!(images.len(), 1);
        let image = &images[0];
        assert!(
            near(image.low, [80.0, 80.0], 0.2) && near(image.high, [120.0, 120.0], 0.2),
            "{:?} {:?}",
            image.low,
            image.high
        );
        assert_eq!(image.at([100.0, 100.0]), bgra(RED));
        assert_eq!(image.at([100.0, 84.0]), bgra(RED));
        for outside in [[82.0, 82.0], [118.0, 82.0], [82.0, 118.0], [118.0, 118.0]] {
            assert_eq!(image.at(outside)[3], 0, "{outside:?}");
        }
    }

    #[test]
    fn an_image_is_cut_to_the_sheet() {
        let over_the_corner = [[-20.0, -10.0], [40.0, -10.0], [40.0, 30.0], [-20.0, 30.0]];
        let off_the_sheet = [[400.0, 10.0], [420.0, 10.0], [420.0, 30.0], [400.0, 30.0]];
        let content = pictures(vec![
            picture(&[RED; 4], 2, over_the_corner),
            picture(&[GREEN; 4], 2, off_the_sheet),
        ]);

        let images = stream_images(&page(content, 297.0, 210.0));

        assert_eq!(images.len(), 1, "what is off the sheet is not written");
        let image = &images[0];
        assert!(
            image.low[0] > -UNIT_MM && image.low[1] > -UNIT_MM,
            "{:?}",
            image.low
        );
        assert!(
            near(image.low, [0.0, 0.0], 0.2) && near(image.high, [40.0, 30.0], 0.2),
            "{:?} {:?}",
            image.low,
            image.high
        );
        assert_eq!(image.at([10.0, 10.0]), bgra(RED));
    }

    #[test]
    fn a_clipped_image_shows_only_inside_its_clips() {
        // The first shows its lower right half; the second lies under a clip
        // over its left half.
        let mut halved = picture(&[RED; 4], 2, QUAD);
        halved.image.verts.truncate(3);
        let mut ringed = picture(&[GREEN; 4], 2, QUAD.map(|[x, y]| [x + 100.0, y]));
        ringed.clips = vec![vec![
            [120.0, 30.0],
            [140.0, 30.0],
            [140.0, 50.0],
            [120.0, 50.0],
        ]];
        let content = pictures(vec![halved, ringed]);

        let images = stream_images(&page(content, 297.0, 210.0));

        assert_eq!(images.len(), 2);
        assert_eq!(images[0].at([55.0, 33.0]), bgra(RED));
        assert_eq!(images[0].at([25.0, 47.0])[3], 0);
        assert_eq!(images[1].at([125.0, 40.0]), bgra(GREEN));
        assert_eq!(images[1].at([155.0, 40.0])[3], 0);
    }

    #[test]
    fn an_image_carries_its_opacity_and_its_own_alpha() {
        let mut faded = picture(&[RED; 4], 2, QUAD);
        faded.image.opacity = 0.5;
        let glass = picture(&[[0, 0, 255, 0]; 4], 2, QUAD);
        let mut solid = glass.clone();
        solid.image.use_alpha = false;

        let mut see_through = page(pictures(vec![faded.clone()]), 297.0, 210.0);
        see_through.options.transparency = true;
        let alpha = stream_images(&see_through)[0].pixels[3];
        assert!((127..=128).contains(&alpha), "{alpha}");
        // Without plotted transparency the image is as solid as its pixels.
        let opaque = stream_images(&page(pictures(vec![faded]), 297.0, 210.0));
        assert_eq!(opaque[0].pixels[3], 255);
        // Its fade shows either way.
        let mut faded = picture(&[RED; 4], 2, QUAD);
        faded.raster_fade = 50;
        let pale = stream_images(&page(pictures(vec![faded]), 297.0, 210.0));
        assert!((127..=128).contains(&pale[0].pixels[3]), "{}", pale[0].pixels[3]);

        // Pixels that are all clear draw nothing; with the image's alpha
        // off they are as solid as their colour.
        assert!(stream_images(&page(pictures(vec![glass]), 297.0, 210.0)).is_empty());
        let solid = stream_images(&page(pictures(vec![solid]), 297.0, 210.0));
        assert_eq!(solid[0].at([40.0, 40.0]), bgra(BLUE));
    }

    #[test]
    fn a_fine_image_is_written_as_fine_as_the_plot_quality_allows() {
        // 400 pixels across 10 mm: over a thousand to the inch.
        let fine = picture(
            &vec![RED; 400 * 400],
            400,
            [[20.0, 20.0], [30.0, 20.0], [30.0, 30.0], [20.0, 30.0]],
        );
        let mut written = page(pictures(vec![fine]), 297.0, 210.0);
        // 150, 300 and 600 pixels to the inch over 10 mm.
        for (quality, columns) in [
            (PlotQuality::Low, 57..=61),
            (PlotQuality::Normal, 115..=121),
            (PlotQuality::High, 233..=239),
        ] {
            written.options.quality = quality;

            let images = stream_images(&written);

            assert!(
                columns.contains(&images[0].cols) && images[0].rows == images[0].cols,
                "{quality:?}: {} by {}",
                images[0].cols,
                images[0].rows
            );
            assert_eq!(images[0].at([25.0, 25.0]), bgra(RED));
        }
    }

    #[test]
    fn an_image_whose_pixels_do_not_fill_its_size_fails_the_export() {
        let mut broken = picture(&[RED; 4], 2, QUAD);
        broken.image.width = 3;
        let written = page(pictures(vec![broken]), 297.0, 210.0);

        let result = build_dwf(
            &[DwfSheet {
                name: "Model",
                page: &written,
            }],
            None,
        );

        assert!(
            result.as_ref().is_err_and(|error| error.contains("bitmap")),
            "{:?}",
            result.map(|bytes| bytes.len())
        );
    }

    #[test]
    fn what_follows_an_image_reads_back_where_it_was_drawn() {
        // A reader that skips the image has not followed the current point
        // through its corners: the stream gives the point again after it.
        let mut content = pictures(vec![picture(&[RED; 4], 2, QUAD)]);
        content.wires = std::sync::Arc::new(vec![PlotWire {
            wire: wire(
                vec![[100.0, 100.0, 0.0], [150.0, 120.0, 0.0]],
                [0.0, 0.0, 0.0, 1.0],
            ),
            draw_depth: 0.5,
        }]);

        let sheet = read(&page(content, 297.0, 210.0));

        let lines = strokes(&sheet);
        assert!(
            near(lines[0][0], [100.0, 100.0], UNIT_MM)
                && near(lines[0][1], [150.0, 120.0], UNIT_MM),
            "{lines:?}"
        );
    }

    #[test]
    fn the_plot_stamp_is_written_on_a_page_that_asks_for_it() {
        let mut stamped = page(PlotContent::default(), 297.0, 210.0);
        stamped.options.stamp = true;

        let sheet = read(&stamped);

        assert_eq!(sheet.texts.len(), 1, "{:?}", sheet.texts);
        let stamp = &sheet.texts[0];
        assert!(
            stamp.text.starts_with("Open CAD Studio | "),
            "{}",
            stamp.text
        );
        // 4 mm in and 3 mm up, six points to the em, a dark grey.
        assert!(
            near(stamp.origin, [4.0, 3.0], UNIT_MM),
            "{:?}",
            stamp.origin
        );
        let em = 6.0 * 25.4 / 72.0;
        assert!(
            (stamp.height - em * CAP_PER_EM).abs() < 0.02,
            "{}",
            stamp.height
        );
        assert_eq!(stamp.color, [64, 64, 64]);
        // And none on a page that does not ask.
        let plain = read(&page(PlotContent::default(), 297.0, 210.0));
        assert!(plain.texts.is_empty(), "{:?}", plain.texts);
    }

    #[test]
    fn the_stamp_stays_on_the_paper_whatever_the_plot_scale_turn_and_window() {
        let mut stamped = page(PlotContent::default(), 297.0, 210.0);
        stamped.options.stamp = true;
        stamped.scale = 0.5;
        stamped.rotation_deg = 90;
        // A plot window far from the stamp's corner.
        stamped.clip = Some((200.0, 200.0, 100.0, 100.0));

        let sheet = read(&stamped);

        // The sheet reads back in drawing units, two to the millimetre.
        assert_eq!(sheet.texts.len(), 1, "{:?}", sheet.texts);
        let stamp = &sheet.texts[0];
        assert!(
            near(stamp.origin, [8.0, 6.0], 2.0 * UNIT_MM),
            "{:?}",
            stamp.origin
        );
        assert!(stamp.rotation.abs() < 1e-6, "{}", stamp.rotation);
        let em = 6.0 * 25.4 / 72.0 * 2.0;
        assert!(
            (stamp.height - em * CAP_PER_EM).abs() < 0.04,
            "{}",
            stamp.height
        );
    }

    #[test]
    fn with_outlines_the_stamp_is_drawn_and_not_written() {
        let mut stamped = page(PlotContent::default(), 297.0, 210.0);
        stamped.options.stamp = true;
        stamped.options.text_as_outlines = true;

        let sheet = read(&stamped);

        assert!(sheet.texts.is_empty(), "{:?}", sheet.texts);
        assert!(!sheet.paths.is_empty(), "the stamp's glyphs");
        // Along the bottom of the paper from 4 mm in, no taller than its line.
        let points: Vec<[f64; 2]> = sheet
            .paths
            .iter()
            .flat_map(|path| &path.subpaths)
            .flat_map(|subpath| &subpath.segments)
            .map(|segment| match segment {
                Segment::Line(a, _) | Segment::Cubic(a, _, _, _) => *a,
            })
            .collect();
        for [x, y] in points {
            assert!(
                (3.5..120.0).contains(&x) && (2.0..6.5).contains(&y),
                "({x}, {y}) is off the stamp's line"
            );
        }
    }

    #[test]
    fn several_sheets_keep_their_names_and_order() {
        let first = page(
            wires(vec![wire(
                vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
                [0.0, 0.0, 0.0, 1.0],
            )]),
            297.0,
            210.0,
        );
        let second = page(
            wires(vec![wire(
                vec![[0.0, 0.0, 0.0], [0.0, 30.0, 0.0]],
                [0.0, 0.0, 0.0, 1.0],
            )]),
            420.0,
            297.0,
        );

        let bytes = build_dwf(
            &[
                DwfSheet {
                    name: "Plan",
                    page: &first,
                },
                DwfSheet {
                    name: "Details",
                    page: &second,
                },
            ],
            None,
        )
        .expect("builds");

        assert_eq!(
            reader::sheet_names(&bytes),
            Some(vec!["Plan".to_string(), "Details".to_string()])
        );
        let details = reader::sheet(&bytes, "Details").expect("the second sheet");
        assert!(near(strokes(&details)[0][1], [0.0, 30.0], UNIT_MM));
        assert!(near(
            [details.rect[2], details.rect[3]],
            [420.0, 297.0],
            UNIT_MM
        ));
    }

    #[test]
    fn a_long_wire_keeps_every_point() {
        // More points than one polyline of the stream can count.
        let points: Vec<[f32; 3]> = (0..70_000)
            .map(|index| [(index % 200) as f32, (index / 200) as f32 * 0.5, 0.0])
            .collect();
        let count = points.len();

        let sheet = read(&page(
            wires(vec![wire(points, [0.0, 0.0, 0.0, 1.0])]),
            297.0,
            210.0,
        ));

        let lines = strokes(&sheet);
        assert_eq!(lines.len(), count - 1);
        assert!(near(lines[count - 2][1], [199.0, 174.5], UNIT_MM));
    }

    #[test]
    fn a_large_sheet_keeps_its_far_points() {
        // Across an A0 sheet: further than a 16-bit step reaches.
        let content = wires(vec![wire(
            vec![[5.0, 5.0, 0.0], [1180.0, 835.0, 0.0], [5.0, 835.0, 0.0]],
            [0.0, 0.0, 0.0, 1.0],
        )]);

        let sheet = read(&page(content, 1189.0, 841.0));

        let lines = strokes(&sheet);
        assert!(near(lines[0][1], [1180.0, 835.0], UNIT_MM), "{lines:?}");
        assert!(near(lines[1][1], [5.0, 835.0], UNIT_MM), "{lines:?}");
    }

    #[test]
    fn a_dashed_wire_is_cut_into_its_dashes() {
        let mut dashed = wire(
            vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
            [0.0, 0.0, 0.0, 1.0],
        );
        dashed.set_dash_pattern(10.0, [6.0, -4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);

        let sheet = read(&page(wires(vec![dashed]), 297.0, 210.0));

        let lines = strokes(&sheet);
        assert!(lines.len() >= 9, "several dashes: {lines:?}");
        let lit: f64 = lines.iter().map(|[a, b]| (b[0] - a[0]).abs()).sum();
        assert!(lit > 50.0 && lit < 75.0, "about six tenths lit: {lit}");
    }

    #[test]
    fn a_page_turned_a_quarter_reads_back_turned() {
        // The page turns the content a quarter: +x of the content runs up
        // the sheet, +y towards its left edge.
        let content = wires(vec![wire(
            vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
            [0.0, 0.0, 0.0, 1.0],
        )]);
        let mut turned = page(content, 210.0, 297.0);
        turned.rotation_deg = 90;

        let sheet = read(&turned);

        let lines = strokes(&sheet);
        assert!(near(lines[0][0], [210.0, 0.0], UNIT_MM), "{lines:?}");
        assert!(near(lines[0][1], [210.0, 100.0], UNIT_MM), "{lines:?}");
    }
}
