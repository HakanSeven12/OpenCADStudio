// Shared plot model — the paper-space geometry every plot backend consumes.
//
// `PdfPageInput`/`PdfPlotOptions` used to live in `pdf_export`, which made the
// scene, the print pipeline and now the SVG exporter all import from the PDF
// backend. The structs themselves are backend-agnostic (wires, hatches,
// images, page size/offset/clip), so they live here; `pdf_export` re-exports
// the historical `Pdf*` names as aliases so existing call sites keep working.

use crate::io::plot_style::PlotStyleTable;
use crate::scene::model::hatch_model::{
    GradientBox, GradientContours, GradientKind, HatchModel, HatchPattern,
};
use crate::scene::WireModel;
pub use crate::scene::PlotImage;

#[derive(Clone, Debug)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub struct PlotWire {
    pub wire: WireModel,
    pub draw_depth: f32,
}

impl std::ops::Deref for PlotWire {
    type Target = WireModel;

    fn deref(&self) -> &Self::Target {
        &self.wire
    }
}

/// Resolve export attribution per occurrence, retaining the handle map for
/// direct, synthetic, and externally constructed plot models.
pub fn wire_layer<'a>(
    wire: &'a WireModel,
    entity_layers: &'a std::collections::HashMap<document::Handle, String>,
) -> Option<&'a str> {
    wire.effective_layer_str().or_else(|| {
        crate::scene::Scene::handle_from_wire_name(&wire.name)
            .and_then(|handle| entity_layers.get(&handle))
            .map(String::as_str)
    })
}

pub fn hatch_layer<'a>(
    hatch: &'a HatchModel,
    entity_layers: &'a std::collections::HashMap<document::Handle, String>,
) -> Option<&'a str> {
    hatch.effective_layer.as_deref().or_else(|| {
        hatch
            .entity
            .and_then(|handle| entity_layers.get(&handle))
            .map(String::as_str)
    })
}

/// Image resolution preset from the plot dialog's Quality dropdown. Vector
/// output is resolution-independent; this only caps raster content. Normal
/// and High keep the native pixels; Low trades raster detail for size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlotQuality {
    Low,
    #[default]
    Normal,
    High,
}

impl PlotQuality {
    /// Accepts the dialog's raw string, including legacy names.
    pub fn from_dialog(value: &str) -> Self {
        match value {
            "Low" | "Draft" => Self::Low,
            "High" | "Presentation" | "Maximum" | "Custom" => Self::High,
            _ => Self::Normal,
        }
    }

    /// Maximum effective DPI for embedded raster images; `None` keeps native pixels.
    pub fn target_dpi(self) -> Option<u32> {
        match self {
            Self::Low => Some(150),
            Self::Normal | Self::High => None,
        }
    }
}

/// Parses a DPI field of the plot dialog. Blank (or zero / non-numeric) means
/// "not set": native raster pixels, full-precision vectors. Decimals such as
/// `600.0` or `600,5` count as typed values instead of silently reading as blank;
/// a comma before exactly three digits is a thousands separator (`1,200`).
pub fn parse_dpi(text: &str) -> Option<u32> {
    let text = text.trim();
    let text = match text.split_once(',') {
        Some((_, tail)) if tail.len() == 3 && tail.bytes().all(|b| b.is_ascii_digit()) => {
            text.replace(',', "")
        }
        _ => text.replace(',', "."),
    };
    let value: f64 = text.parse().ok()?;
    if !value.is_finite() || value < 0.5 {
        return None;
    }
    Some(value.round().min(u32::MAX as f64) as u32)
}

/// The shaded-viewport plot modes, in dialog, listing and validation order.
pub const SHADE_PLOT_MODES: &[&str] = &[
    "As displayed",
    "2D Wireframe",
    "3D Wireframe",
    "Hidden Line",
    "Flat Shaded",
    "Gouraud Shaded",
    "Flat Shaded + Edges",
    "Gouraud Shaded + Edges",
];

/// Output controls shared by preview, plot exports, and printer rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlotOptions {
    pub object_lineweights: bool,
    pub scale_lineweights: bool,
    pub transparency: bool,
    pub stamp: bool,
    pub merge_lines: bool,
    pub quality: PlotQuality,
    /// Raster image resolution cap in DPI; overrides `quality` when set.
    pub raster_dpi: Option<u32>,
    /// Vector resolution in DPI: path points snap to that grid on paper,
    /// trading precision for size. `None` keeps full precision.
    pub vector_dpi: Option<u32>,
    /// SVG: emit positioned glyph geometry instead of visible `<text>` runs.
    /// PDF has its own text pipeline and does not read this flag.
    pub text_as_outlines: bool,
    /// SVG: keep stroke widths constant under subsequent SVG transforms.
    /// CAD plot scale is unchanged and PDF ignores this flag.
    pub non_scaling_stroke: bool,
    /// SVG: tag every drawn item with its drawing layer as a `data-layer`
    /// group, so SVG consumers can toggle layers dynamically in CSS. PDF
    /// ignores this flag.
    pub layer_attributes: bool,
    /// PDF: put each drawing layer in its own PDF layer (optional content
    /// group). Off gives a flat PDF, which some signing and filing
    /// systems require. SVG ignores this flag.
    pub pdf_layers: bool,
}

/// End indexes of the first paper/model render group in each flat input list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlotGroupSplits {
    pub wires: usize,
    pub hatches: usize,
    pub wipeouts: usize,
    pub images: usize,
}

#[derive(Default)]
pub struct PlotContent {
    pub wires: std::sync::Arc<Vec<PlotWire>>,
    pub hatches: Vec<HatchModel>,
    pub wipeouts: Vec<HatchModel>,
    pub images: Vec<PlotImage>,
    pub group_splits: PlotGroupSplits,
    /// Legacy handle-based layer fallback. Per-occurrence `effective_layer`
    /// metadata takes precedence for expanded block and xref content.
    pub entity_layers: std::collections::HashMap<document::Handle, String>,
    /// Effective STB style keyed by the plotted object and optional block member.
    pub entity_plot_styles:
        std::collections::HashMap<(document::Handle, Option<document::Handle>), String>,
    /// The hyperlinks of the plotted objects, for formats that carry links.
    pub links: Vec<PlotLink>,
    /// The name links reach this page by, when a page of the same file is
    /// their target (a named destination of the PDF).
    pub destination: Option<String>,
    /// The layout this page plots: its bookmark in a PDF of several pages.
    pub sheet_name: Option<String>,
    /// What a length on the page measures in the drawing, for formats a
    /// viewer can measure in: the whole page first, then each viewport.
    pub scales: Vec<PlotScaleArea>,
    /// The data of the plotted block references with attributes, for formats
    /// that carry object data (the PDF's `/UserProperties`).
    pub object_data: Vec<ObjectData>,
    /// The `object_data` entry a plotted object belongs to: the block
    /// reference itself and each of its attributes.
    pub object_of: std::collections::HashMap<document::Handle, usize>,
}

/// The scale of an area of a plotted page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlotScaleArea {
    /// The area in drawing coordinates (`[x0, y0, x1, y1]`); `None` for the
    /// whole page.
    pub area: Option<[f64; 4]>,
    /// Measured units per plotted unit: 1 for the page itself, the model
    /// height over the paper height for a viewport.
    pub ratio: f64,
    /// The sign of the measured units (`mm`, `m`); empty when unitless.
    pub unit: &'static str,
}

impl PlotContent {
    /// The named plot style of the object `wire` belongs to.
    pub fn wire_plot_style(&self, wire: &WireModel) -> Option<&str> {
        let handle = crate::scene::Scene::handle_from_wire_name(&wire.name)?;
        self.entity_plot_styles
            .get(&(handle, wire.block_member_handle()))
            .map(String::as_str)
    }

    /// The named plot style of the object `hatch` belongs to.
    pub fn hatch_plot_style(&self, hatch: &HatchModel) -> Option<&str> {
        self.entity_plot_styles
            .get(&(hatch.entity?, None))
            .map(String::as_str)
    }
}

/// The data of one plotted object: its name and its properties as
/// `(name, value)` pairs, in the order they are listed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectData {
    pub name: String,
    pub properties: Vec<(String, String)>,
}

/// A hyperlink on a plotted object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlotLink {
    /// The object the link sits on: its plotted geometry is the link's area.
    pub entity: Option<document::Handle>,
    /// The area in drawing coordinates (`[x0, y0, x1, y1]`) where the object
    /// plots nothing, such as a text of spaces.
    pub bounds: Option<[f64; 4]>,
    /// The address as stored: a web address, a file, or empty for the
    /// drawing itself.
    pub url: String,
    /// The named location: a layout or a view.
    pub location: String,
    /// The folder a relative file address is taken from.
    pub base: Option<std::path::PathBuf>,
    /// A page of the same file the link opens (its `destination`), when the
    /// target is one of the pages written with it.
    pub destination: Option<String>,
}

impl PlotLink {
    /// A web, mail or other address with a scheme, not a file.
    pub fn is_web(&self) -> bool {
        let url = self.url.trim();
        let scheme = url.split_once(':').map(|(scheme, _)| scheme).unwrap_or("");
        // `C:` is a drive, not a scheme.
        scheme.len() > 1
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    }

    /// The drawing a file link opens: its address taken from `base` when
    /// relative, the drawing `own` for an empty address. `None` for a web
    /// address.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn drawing(&self, own: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
        let url = self.url.trim().trim_matches('"');
        if url.is_empty() {
            return own.map(std::path::Path::to_path_buf);
        }
        if self.is_web() && !url.to_ascii_lowercase().starts_with("file:") {
            return None;
        }
        let url = url
            .strip_prefix("file:///")
            .map(|rest| {
                if cfg!(windows) {
                    rest.to_string()
                } else {
                    format!("/{rest}")
                }
            })
            .unwrap_or_else(|| url.to_string());
        let mut path = std::path::PathBuf::from(&url);
        let base = self.base.clone().unwrap_or_default();
        // A link written on Windows names its folders with backslashes.
        #[cfg(not(windows))]
        if url.contains('\\') && !(crate::servers::allowed(&url) && base.join(&path).exists()) {
            path = std::path::PathBuf::from(url.replace('\\', "/"));
        }
        if path.is_relative() {
            path = base.join(path);
        }
        // Only a link to a drawing of this plot matters: no server is needed.
        if !crate::servers::allowed(&path.to_string_lossy()) {
            return Some(path);
        }
        Some(std::fs::canonicalize(&path).unwrap_or(path))
    }

    /// The layouts the named location can mean: the whole location, and the
    /// layout of a `view,layout` pair.
    pub fn layout_candidates(&self) -> Vec<&str> {
        let location = self.location.trim();
        let mut names = vec![location];
        if let Some((_, layout)) = location.rsplit_once(',') {
            names.push(layout.trim());
        }
        names.retain(|name| !name.is_empty());
        names
    }
}

/// Owned geometry and settings for one plot page.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub struct PlotPage {
    pub content: PlotContent,
    /// Page dimensions in mm, after any 90/270-degree rotation.
    pub paper_w: f64,
    pub paper_h: f64,
    /// Absolute-world offsets stay f64 to preserve local detail at UTM coordinates.
    pub offset_x: f64,
    pub offset_y: f64,
    pub rotation_deg: i32,
    /// Counter-clockwise turn (radians) of the offset content before scale
    /// and page rotation: a model plot of a twisted view comes out as seen on
    /// screen. `clip` is in the turned space.
    pub content_rotation: f64,
    pub scale: f32,
    pub clip: Option<(f32, f32, f32, f32)>,
    pub options: PlotOptions,
    pub plot_style: Option<PlotStyleTable>,
    /// Explicit model-space GeoPDF registration. Plot-file export may consume
    /// this; preview and ordinary printing always ignore it.
    pub geopdf: Option<crate::output::geopdf_export::GeoPdfFrame>,
    /// The stamp `options.stamp` asks for, as set up; `None`: the plain one.
    pub stamp: Option<crate::output::plot_stamp::PlotStamp>,
}

/// Bounds of the rectangle `[x0, y0, x1, y1]` turned counter-clockwise by
/// `angle` radians about the origin.
pub fn turned_bounds(angle: f64, [x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
    if angle == 0.0 {
        return [x0, y0, x1, y1];
    }
    let (sin, cos) = angle.sin_cos();
    let mut out = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
        let (tx, ty) = (cos * x - sin * y, sin * x + cos * y);
        out = [out[0].min(tx), out[1].min(ty), out[2].max(tx), out[3].max(ty)];
    }
    out
}

impl PlotPage {
    /// Bounds of the plotted part of the drawing, in the coordinates of
    /// `content`, a little beyond the sheet or the plot window.
    pub(super) fn drawn_window(&self) -> Option<[f64; 4]> {
        const MARGIN_MM: f64 = 25.0;
        let scale = f64::from(self.scale);
        if !(scale.is_finite() && scale > 0.0) {
            return None;
        }
        let (w, h) = if matches!(self.rotation_deg, 90 | 270) {
            (self.paper_h / scale, self.paper_w / scale)
        } else {
            (self.paper_w / scale, self.paper_h / scale)
        };
        let [x, y, w, h] = self
            .clip
            .map_or([0.0, 0.0, w, h], |(x, y, w, h)| [x, y, w, h].map(f64::from));
        let turned = turned_bounds(-self.content_rotation, [x, y, x + w, y + h]);
        let margin = MARGIN_MM / scale;
        let window = [
            turned[0] - self.offset_x - margin,
            turned[1] - self.offset_y - margin,
            turned[2] - self.offset_x + margin,
            turned[3] - self.offset_y + margin,
        ];
        window.iter().all(|v| v.is_finite()).then_some(window)
    }

    pub fn validate_plot_styles(
        &self,
        fallback: Option<&PlotStyleTable>,
    ) -> Result<(), String> {
        let Some(table) = self
            .plot_style
            .as_ref()
            .or(fallback)
            .filter(|table| table.is_stb)
        else {
            return Ok(());
        };
        for ((handle, member), style) in &self.content.entity_plot_styles {
            let matches = table
                .named_entries
                .keys()
                .filter(|entry| entry.eq_ignore_ascii_case(style))
                .count();
            if matches != 1 {
                let object = member.unwrap_or(*handle);
                return Err(format!(
                    "Table {:?}, object {object}: style {style:?} has {matches} matches.",
                    table.name,
                ));
            }
        }
        Ok(())
    }
}

impl Default for PlotOptions {
    fn default() -> Self {
        Self {
            object_lineweights: true,
            scale_lineweights: false,
            transparency: false,
            stamp: false,
            merge_lines: false,
            quality: PlotQuality::Normal,
            raster_dpi: None,
            vector_dpi: None,
            text_as_outlines: false,
            non_scaling_stroke: false,
            layer_attributes: false,
            pdf_layers: true,
        }
    }
}

/// A circle or arc wire as cubic Bézier spans `[start, control, control,
/// end]`, in the coordinates of its own points, so a plot draws the true
/// curve instead of the screen's chords (#2854). The wire's tangent geometry
/// only says that it is one circle or arc; the curve is fitted to the points,
/// which a layout viewport has already carried onto the sheet. A spline or
/// ellipse wire (no straight-segment vertices, no circle) is drawn through
/// its points by [`smooth_spans`] (#3526). `None` for any other wire, or when
/// a point is off that circle: the chords are plotted. A polyline with arc
/// segments draws each arc between its vertices as its curve and each line
/// as a straight span (#5488); its arcs may also come as a wire of their own,
/// pen-up separated.
pub fn wire_arc_beziers(wire: &WireModel, view_h: f64) -> Option<Vec<[glam::DVec2; 4]>> {
    if wire.world_width > 0.0 {
        return None;
    }
    wire_curve_spans(wire, view_h)
}

/// [`wire_arc_beziers`] for a wire drawn as its centre line only (a band's
/// width left out, as the clipboard's outlines do).
pub fn wire_curve_spans(wire: &WireModel, view_h: f64) -> Option<Vec<[glam::DVec2; 4]>> {
    use crate::scene::model::wire_model::TangentGeom;
    use glam::DVec2;
    let arc = matches!(
        wire.tangent_geoms.as_slice(),
        [TangentGeom::Circle { .. } | TangentGeom::PlanarCircle { .. } | TangentGeom::Arc { .. }]
    );
    let sampled = wire.key_vertices.is_empty()
        && matches!(
            wire.tangent_geoms.as_slice(),
            [] | [TangentGeom::PlanarEllipse { .. }]
        );
    let polyline = !wire.key_vertices.is_empty()
        && wire
            .tangent_geoms
            .iter()
            .any(|geom| matches!(geom, TangentGeom::Arc { .. }));
    // A polyline's arcs, apart from its lines and vertices.
    let arcs = wire.key_vertices.is_empty() && wire.tangent_geoms.len() > 1 && arc_runs(wire);
    if !(arc || sampled || polyline || arcs)
        || wire.point_marker.is_some()
        || wire.stub().is_some()
        || wire.points.len() < if arc { 5 } else { 3 }
    {
        return None;
    }
    let points: Vec<DVec2> = (0..wire.points.len())
        .map(|index| wire.point_world(index, view_h).truncate())
        .collect();
    if arcs {
        return arc_run_spans(&points);
    }
    if polyline && !arc {
        let keys: Vec<DVec2> = wire
            .key_vertices
            .iter()
            .map(|&[x, y, _]| DVec2::new(x, y))
            .collect();
        return polyline_spans(&points, &keys);
    }
    // A NaN pen-up (a clipped or dashed piece) is left to the chords.
    if !points.iter().all(|point| point.is_finite()) {
        return None;
    }
    if arc {
        circle_beziers(&points)
    } else {
        smooth_spans(&points)
    }
}

/// One stroke along the centre line of a constant-width band: the start, then
/// each step's end with the control points of a curved one. `closed` when the
/// last step ends on the start, so the backend closes the path and that corner
/// gets its join like the others.
pub struct BandPath {
    pub start: glam::DVec2,
    pub steps: Vec<(Option<[glam::DVec2; 2]>, glam::DVec2)>,
    pub closed: bool,
}

/// Whether each pen-up separated run of the wire is an arc, or a single chord
/// beside one as [`join_bands`] puts them.
fn arc_runs(wire: &WireModel) -> bool {
    use crate::scene::model::wire_model::TangentGeom;
    let geoms = &wire.tangent_geoms;
    let arcs = geoms.iter().filter(|geom| matches!(geom, TangentGeom::Arc { .. })).count();
    if arcs == geoms.len() {
        return arcs > 0;
    }
    let mut runs = wire.points.split(|point| !point.iter().all(|v| v.is_finite()));
    arcs > 0
        && geoms.iter().all(|geom| match (geom, runs.next()) {
            (TangentGeom::Arc { .. }, Some(_)) => true,
            (TangentGeom::Line { .. }, Some(run)) => run.len() == 2,
            _ => false,
        })
        && runs.next().is_none()
}

/// The wires with the pieces of each wide polyline in one wire. Its arcs and
/// its straight segments are bands of their own for the screen; stroked apart
/// they leave a hairline of the background where they meet (#2200 closes the
/// turns), so [`band_paths`] gets them together.
pub fn join_bands(wires: &[PlotWire]) -> Vec<std::borrow::Cow<'_, PlotWire>> {
    use crate::scene::model::wire_model::TangentGeom;
    use std::borrow::Cow;
    let plain = |wire: &PlotWire| {
        wire.world_width > 0.0
            && wire.pattern_length() <= 0.0
            && wire.taper_widths.is_empty()
            && wire.point_marker.is_none()
            && wire.stub().is_none()
            && wire.render_instance.is_none()
            && wire.fill_tris.is_empty()
            && wire.text_verts.is_empty()
            && wire.searchable_text.is_empty()
    };
    let arcs = |wire: &PlotWire| {
        !wire.tangent_geoms.is_empty()
            && wire.tangent_geoms.iter().all(|geom| matches!(geom, TangentGeom::Arc { .. }))
            && wire.points.split(|point| !point[0].is_finite()).count() == wire.tangent_geoms.len()
    };
    let lines = |wire: &PlotWire| {
        wire.tangent_geoms.iter().all(|geom| matches!(geom, TangentGeom::Line { .. }))
    };
    let same_band = |a: &PlotWire, b: &PlotWire| {
        a.name == b.name
            && crate::scene::Scene::handle_from_wire_name(&a.name).is_some()
            && a.block_member() == b.block_member()
            && a.draw_depth.to_bits() == b.draw_depth.to_bits()
            && a.world_width.to_bits() == b.world_width.to_bits()
            && a.line_weight_px.to_bits() == b.line_weight_px.to_bits()
            && a.color == b.color
            && a.aci == b.aci
            && a.plot_visible == b.plot_visible
            && a.effective_layer_str() == b.effective_layer_str()
            && match (&a.plot_clip, &b.plot_clip) {
                (Some(a), Some(b)) => a[..] == b[..],
                (None, None) => true,
                _ => false,
            }
    };
    let mut out: Vec<Cow<PlotWire>> = Vec::with_capacity(wires.len());
    let mut index = 0;
    while index < wires.len() {
        let first = &wires[index];
        let piece = |wire: &PlotWire| plain(wire) && (arcs(wire) || lines(wire));
        let count = if piece(first) {
            1 + wires[index + 1..]
                .iter()
                .take_while(|wire| same_band(first, wire) && piece(wire))
                .count()
        } else {
            1
        };
        let group = &wires[index..index + count];
        index += count;
        if count == 1 || !group.iter().any(arcs) {
            out.extend(group.iter().map(Cow::Borrowed));
            continue;
        }
        let mut points: Vec<[f32; 3]> = Vec::new();
        let mut low: Vec<[f32; 3]> = Vec::new();
        let mut geoms = Vec::new();
        let mut aabb = first.aabb;
        for wire in group {
            let residual = |i: usize| wire.points_low.get(i).unwrap_or([0.0; 3]);
            let mut run = |range: std::ops::Range<usize>| {
                if !points.is_empty() {
                    points.push([f32::NAN; 3]);
                    low.push([0.0; 3]);
                }
                points.extend(range.clone().map(|i| wire.points[i]));
                low.extend(range.map(residual));
            };
            if arcs(wire) {
                run(0..wire.points.len());
                geoms.extend(wire.tangent_geoms.iter().cloned());
            } else {
                for i in 1..wire.points.len() {
                    let (p1, p2) = (wire.points[i - 1], wire.points[i]);
                    if p1[0].is_finite() && p2[0].is_finite() {
                        run(i - 1..i + 1);
                        geoms.push(TangentGeom::Line { p1, p2 });
                    }
                }
            }
            aabb = [
                aabb[0].min(wire.aabb[0]),
                aabb[1].min(wire.aabb[1]),
                aabb[2].max(wire.aabb[2]),
                aabb[3].max(wire.aabb[3]),
            ];
        }
        let mut joined = first.clone();
        joined.wire.aabb = aabb;
        joined.wire.points = points.into();
        joined.wire.points_low = low.into();
        joined.wire.key_vertices = Vec::new();
        joined.wire.set_tangent_geoms(geoms);
        out.push(Cow::Owned(joined));
    }
    out
}

/// The part of the segment `start`-`end` inside `window`, as fractions of it.
fn span_in_window(start: glam::DVec2, end: glam::DVec2, window: [f64; 4]) -> Option<[f64; 2]> {
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for axis in 0..2 {
        let (at, step) = (start[axis], end[axis] - start[axis]);
        let (low, high) = (window[axis], window[axis + 2]);
        if step == 0.0 {
            if at < low || at > high {
                return None;
            }
            continue;
        }
        let (a, b) = ((low - at) / step, (high - at) / step);
        from = from.max(a.min(b));
        to = to.min(a.max(b));
    }
    (from <= to).then_some([from, to])
}

/// The lit parts of segment `index` of a dashed wire, from `start` to `end`,
/// as fractions of it: exactly 0 and 1 where a dash reaches its ends. Only what
/// `window` shows is cut into dashes; a line can be thousands of sheets long.
pub(super) fn segment_dashes(
    wire: &WireModel,
    dashes: &crate::scene::pipeline::wire_gpu::WireDashes,
    index: usize,
    [start, end]: [glam::DVec2; 2],
    dot: f32,
    window: Option<[f64; 4]>,
) -> Vec<[f64; 2]> {
    let half = 0.5 * f64::from(wire.world_width.max(0.0));
    let span = match window {
        Some([x0, y0, x1, y1]) => {
            span_in_window(start, end, [x0 - half, y0 - half, x1 + half, y1 + half])
        }
        None => Some([0.0, 1.0]),
    };
    let Some([from, to]) = span else {
        return Vec::new();
    };
    let (first, last) = (f64::from(dashes.dists[index]), f64::from(dashes.dists[index + 1]));
    let station = |t: f64| (first + (last - first) * t) as f32;
    let place = |t: f32| match t {
        t if t <= 1e-5 => from,
        t if t >= 1.0 - 1e-5 => to,
        t => from + (to - from) * f64::from(t),
    };
    crate::output::pdf_export::dash_ranges(
        station(from),
        station(to),
        dashes.run_totals[index],
        wire.pattern_length(),
        &wire.pattern(),
        dot,
    )
    .into_iter()
    .map(|range| range.map(place))
    .collect()
}

/// The dashes of a wire in world coordinates, cut as the screen lays them out:
/// a run ends on dashes and a closed one holds whole periods. A dash running on
/// across a vertex is one run. `None` for a solid wire, and for a pattern
/// shorter on paper than a pen resolves; `scale` is paper millimetres per unit.
/// `dot_mm` is the length of a dot on paper, `window` what the page shows.
pub fn dash_runs(
    wire: &WireModel,
    view_h: f64,
    scale: f32,
    dot_mm: f32,
    window: Option<[f64; 4]>,
) -> Option<Vec<Vec<glam::DVec2>>> {
    if !plots_dashed(wire, scale) {
        return None;
    }
    let dashes = crate::scene::pipeline::wire_gpu::wire_distances(wire);
    let mut runs: Vec<Vec<glam::DVec2>> = Vec::new();
    let mut run: Vec<glam::DVec2> = Vec::new();
    for index in 0..wire.points.len().saturating_sub(1) {
        if !wire.points[index][0].is_finite() || !wire.points[index + 1][0].is_finite() {
            runs.push(std::mem::take(&mut run));
            continue;
        }
        let start = wire.point_world(index, view_h).truncate();
        let end = wire.point_world(index + 1, view_h).truncate();
        let point = |t: f64| start + (end - start) * t;
        let dot = dot_mm / scale.max(1e-6);
        let ranges = segment_dashes(wire, &dashes, index, [start, end], dot, window);
        if ranges.is_empty() {
            runs.push(std::mem::take(&mut run));
        }
        for [from, to] in ranges {
            if from > 0.0 || run.is_empty() {
                runs.push(std::mem::take(&mut run));
                run.push(point(from));
            }
            run.push(point(to));
            if to < 1.0 {
                runs.push(std::mem::take(&mut run));
            }
        }
    }
    runs.push(run);
    runs.retain(|run| run.len() >= 2);
    Some(runs)
}

/// Whether a wire has dashes that a pen can tell apart on the paper.
fn plots_dashed(wire: &WireModel, scale: f32) -> bool {
    let pattern_len = wire.pattern_length();
    pattern_len > 1e-6
        && wire.pattern().iter().any(|v| *v != 0.0)
        && pattern_len * scale >= crate::output::pdf_export::MIN_PLOT_PATTERN_MM
}

/// The cosine of a turn too small to see: two bands meeting so are one.
const SMOOTH: f64 = 1.0 - 1e-5;

impl BandPath {
    fn at(&self, end: bool) -> glam::DVec2 {
        self.steps.last().filter(|_| end).map_or(self.start, |last| last.1)
    }

    /// The direction the path would run on in, past its end or its start.
    fn leaves(&self, end: bool) -> glam::DVec2 {
        let n = self.steps.len();
        let from = match (end, n) {
            (_, 0) => self.start,
            (true, 1) => self.steps[0].0.map_or(self.start, |c| c[1]),
            (true, _) => self.steps[n - 1].0.map_or(self.steps[n - 2].1, |c| c[1]),
            (false, _) => self.steps[0].0.map_or(self.steps[0].1, |c| c[0]),
        };
        (self.at(end) - from).normalize_or_zero()
    }

    /// Whether the end (or start) of this path and that of `other` draw as one
    /// where they meet: two lines turn with a mitre, a turn at an arc is
    /// bevelled by triangles of its own.
    fn runs_into(&self, end: bool, other: &Self, other_end: bool) -> bool {
        let line = |path: &Self, end: bool| {
            let step = if end { path.steps.last() } else { path.steps.first() };
            step.is_some_and(|step| step.0.is_none())
        };
        line(self, end) && line(other, other_end)
            || self.leaves(end).dot(-other.leaves(other_end)) > SMOOTH
    }

    fn reversed(self) -> Self {
        let mut points = vec![self.start];
        points.extend(self.steps.iter().map(|step| step.1));
        let steps = (0..self.steps.len())
            .rev()
            .map(|i| (self.steps[i].0.map(|[c1, c2]| [c2, c1]), points[i]))
            .collect();
        BandPath { start: points[points.len() - 1], steps, closed: self.closed }
    }
}

/// The paths with those that run on into each other as one. Where
/// more than two meet, nothing tells which belong together, so they stay.
fn link_paths(paths: Vec<BandPath>) -> Vec<BandPath> {
    // Every path end by its x, so a partner is found among its neighbours.
    let mut ends: Vec<(glam::DVec2, usize, bool)> = paths
        .iter()
        .enumerate()
        .flat_map(|(i, path)| [false, true].map(|end| (path.at(end), i, end)))
        .collect();
    ends.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    let partner = |path: usize, end: bool| {
        let p = paths[path].at(end);
        let from = ends.partition_point(|other| other.0.x < p.x - 1e-4);
        let mut near = ends[from..]
            .iter()
            .take_while(|other| other.0.x <= p.x + 1e-4)
            .filter(|other| other.0.distance(p) <= 1e-4 && (other.1, other.2) != (path, end));
        let &(_, other, other_end) = near.next()?;
        (near.next().is_none() && paths[path].runs_into(end, &paths[other], other_end))
            .then_some((other, other_end))
    };
    let links: Vec<[Option<(usize, bool)>; 2]> =
        (0..paths.len()).map(|i| [partner(i, false), partner(i, true)]).collect();
    let mut paths: Vec<Option<BandPath>> = paths.into_iter().map(Some).collect();
    let mut out = Vec::new();
    // The chains from their free ends first, then the rings.
    let mut starts: Vec<(usize, bool)> = (0..links.len())
        .flat_map(|i| [(i, false), (i, true)])
        .filter(|&(i, end)| links[i][usize::from(end)].is_none())
        .collect();
    starts.extend((0..links.len()).map(|i| (i, false)));
    for (first, entered) in starts {
        let (mut index, mut entry) = (first, entered);
        let mut chain: Option<BandPath> = None;
        while let Some(path) = paths[index].take() {
            let path = if entry { path.reversed() } else { path };
            match &mut chain {
                Some(chain) => chain.steps.extend(path.steps),
                None => chain = Some(path),
            }
            let Some(next) = links[index][usize::from(!entry)] else {
                break;
            };
            (index, entry) = next;
        }
        out.extend(chain);
    }
    out
}

/// The centre lines of a wide polyline's constant band. Its pieces arrive pen-up
/// separated; where one starts on the end of the one before, or the last one
/// ends on the first one's start, they are one path. Arcs are their curves, and
/// a path running on smoothly into another one, whichever way that one is
/// drawn, takes it in.
pub fn band_paths(wire: &WireModel, view_h: f64) -> Vec<BandPath> {
    use glam::DVec2;
    // Without vertices nothing tells a curve's chords from a polyline's edges.
    let arcs = arc_runs(wire);
    // A turn between a line and an arc is bevelled, by triangles of its own.
    let bevelled = arcs
        && wire
            .tangent_geoms
            .iter()
            .any(|geom| matches!(geom, crate::scene::model::wire_model::TangentGeom::Line { .. }));
    let spans = (!wire.key_vertices.is_empty() || wire.tangent_geoms.len() == 1 || arcs)
        .then(|| wire_curve_spans(wire, view_h))
        .flatten();
    let steps: Vec<[DVec2; 4]> = spans.unwrap_or_else(|| {
        let points: Vec<DVec2> = (0..wire.points.len())
            .map(|index| wire.point_world(index, view_h).truncate())
            .collect();
        points
            .windows(2)
            .filter(|pair| pair[0].is_finite() && pair[1].is_finite())
            .map(|pair| [pair[0], pair[0].lerp(pair[1], 1.0 / 3.0), pair[0].lerp(pair[1], 2.0 / 3.0), pair[1]])
            .collect()
    });
    // Sheet millimetres: a pen cannot show a gap this small.
    let meet = |a: DVec2, b: DVec2| a.distance(b) <= 1e-4;
    let mut paths: Vec<BandPath> = Vec::new();
    for [p, c1, c2, q] in steps {
        if p == q {
            continue;
        }
        let bend = |c: DVec2| (c - p).perp_dot(q - p).abs() / (q - p).length_squared();
        let controls = (bend(c1).max(bend(c2)) > 1e-9).then_some([c1, c2]);
        let piece = BandPath { start: p, steps: vec![(controls, q)], closed: false };
        match paths.last_mut() {
            Some(path)
                if meet(path.at(true), p) && (!bevelled || path.runs_into(true, &piece, false)) =>
            {
                path.steps.extend(piece.steps);
            }
            _ => paths.push(piece),
        }
    }
    let end = |path: &BandPath| path.steps.last().map_or(path.start, |last| last.1);
    if bevelled {
        paths = link_paths(paths);
    } else if paths.len() > 1 && meet(end(&paths[paths.len() - 1]), paths[0].start) {
        if let Some(mut tail) = paths.pop() {
            tail.steps.append(&mut paths[0].steps);
            paths[0].start = tail.start;
            paths[0].steps = tail.steps;
        }
    }
    for path in &mut paths {
        path.closed = path.steps.len() > 1
            && meet(end(path), path.start)
            && (!bevelled || path.runs_into(true, path, false));
        if path.closed {
            // A straight step back is the closing edge itself.
            if path.steps.len() > 2 && path.steps.last().is_some_and(|last| last.0.is_none()) {
                path.steps.pop();
            } else if let Some(last) = path.steps.last_mut() {
                last.1 = path.start;
            }
        }
    }
    paths
}

/// A piece of a band whose width varies along it.
pub enum TaperPiece {
    /// The corners of the area the segment covers.
    Quad([glam::DVec2; 4]),
    /// A segment without width: a line at the pen's weight.
    Line(glam::DVec2, glam::DVec2),
}

/// The pieces of a tapered band, in the coordinates of the wire's points. Two
/// straight segments of one width at their common vertex are mitred there. One
/// with dashes comes in a piece for each, by `scale`, `dot_mm` and `window` as
/// in [`dash_runs`].
pub fn taper_pieces(
    wire: &WireModel,
    view_h: f64,
    scale: f32,
    dot_mm: f32,
    window: Option<[f64; 4]>,
) -> Vec<TaperPiece> {
    use crate::entities::common::{mitre_wide_joins, polyline_segment_fill, WideSegment};
    use glam::DVec2;
    let at = |i: usize| wire.point_world(i, view_h).truncate();
    let half = |i: usize| wire.taper_widths.get(i).copied().unwrap_or(0.0) * 0.5;
    let Some(origin) = (0..wire.points.len()).map(at).find(|p| p.is_finite()) else {
        return Vec::new();
    };
    let dashes = plots_dashed(wire, scale)
        .then(|| crate::scene::pipeline::wire_gpu::wire_distances(wire));
    let dot = dot_mm / scale.max(1e-6);
    let mut pieces = Vec::new();
    let mut segments: Vec<WideSegment> = Vec::new();
    let mut bands = Vec::new();
    for i in 0..wire.points.len().saturating_sub(1) {
        let (start, end) = (at(i), at(i + 1));
        if !start.is_finite() || !end.is_finite() || start.distance(end) <= 1e-12 {
            continue;
        }
        let drawn = match &dashes {
            Some(dashes) => segment_dashes(wire, dashes, i, [start, end], dot, window),
            None => vec![[0.0, 1.0]],
        };
        for [from, to] in drawn {
            let place = |t: f64| if t == 1.0 { end } else { start.lerp(end, t) };
            let width = |t: f64| half(i) + (half(i + 1) - half(i)) * t as f32;
            let (a, b, wa, wb) = (place(from), place(to), width(from), width(to));
            if wa <= 0.0 && wb <= 0.0 {
                pieces.push(TaperPiece::Line(a, b));
                continue;
            }
            let (p, q) = ((a - origin).as_vec2().to_array(), (b - origin).as_vec2().to_array());
            if let Some(band) = polyline_segment_fill(p, q, wa, wb, 0.0) {
                segments.push((p, q, wa, wb, 0.0));
                bands.push(band);
            }
        }
    }
    let ring = segments.len() > 2;
    mitre_wide_joins(&mut bands, &segments, ring);
    pieces.extend(bands.iter().filter_map(|band| {
        let corner = |k: usize| band.get(k).map(|c| origin + DVec2::new(c[0].into(), c[1].into()));
        Some(TaperPiece::Quad([corner(0)?, corner(1)?, corner(2)?, corner(3)?]))
    }));
    pieces
}

/// How far the halo of a plotted text reaches at most, in millimetres on the
/// paper; around small text it reaches one glyph unit (a capital is 9). About
/// what the text shader draws (`HALO_PX` in text_halo.wgsl).
pub const HALO_MM: f64 = 0.5;

/// The halo of one plotted glyph: a pen in the paper's colour along these
/// lines, drawn before the glyphs, `reach` wider on both sides than what the
/// glyph draws there.
pub struct GlyphHalo {
    pub lines: Vec<Vec<[f64; 2]>>,
    /// The lines are the outline of a filled glyph, which has no pen.
    pub outline: bool,
    pub reach: f64,
}

/// `most`: [`HALO_MM`] in the units the quad is placed in.
pub fn glyph_halo(
    basis: &crate::scene::text::glyph_to_world::QuadBasis,
    glyph: &crate::scene::text::sdf_atlas::GlyphExport,
    most: f64,
) -> GlyphHalo {
    let outline = !glyph.fill_tris.is_empty();
    let mut lines = if outline {
        merged_outline(glyph.fill_tris.as_chunks::<3>().0.iter().map(|triangle| &triangle[..]))
    } else {
        glyph.strokes.iter().filter(|stroke| stroke.len() > 1).cloned().collect()
    };
    if outline {
        for ring in &mut lines {
            ring.extend(ring.first().copied());
        }
    }
    GlyphHalo {
        lines: lines.iter().map(|line| line.iter().map(|point| basis.world(point)).collect()).collect(),
        outline,
        reach: basis.glyph_unit().min(most),
    }
}

/// The halo's colour around a text that plots in `text`: the paper's, or black
/// when the text has about the colour of the paper.
pub fn halo_tone(text: [f32; 3]) -> [f32; 3] {
    [if text.iter().all(|channel| *channel > 0.9) { 0.0 } else { 1.0 }; 3]
}

/// The outline of an area given as pieces that meet along whole edges (the
/// triangles of a fill, the quads of a band), as closed rings for a nonzero
/// fill. Filled one by one, the pieces show a hairline of paper between them in
/// a viewer that smooths edges. An edge two pieces share is left out; pieces
/// that overlap, or that meet along part of an edge, stay whole in the one path.
pub fn merged_outline<'a>(pieces: impl Iterator<Item = &'a [[f32; 2]]>) -> Vec<Vec<[f32; 2]>> {
    type Key = [u32; 2];
    // `+ 0.0` makes a negative zero equal to zero.
    let key = |p: [f32; 2]| -> Key { p.map(|v| (v + 0.0).to_bits()) };
    let point = |k: Key| k.map(f32::from_bits);
    // The edges left so far, by their start: every piece runs the same way
    // round, so a shared edge comes once in each direction.
    let mut edges: rustc_hash::FxHashMap<Key, Vec<Key>> = Default::default();
    let mut starts = Vec::new();
    for piece in pieces {
        let mut keys: Vec<Key> = piece.iter().map(|&p| key(p)).collect();
        keys.dedup();
        if keys.len() > 1 && keys.first() == keys.last() {
            keys.pop();
        }
        let next = |i: usize| (i + 1) % keys.len();
        let double_area: f64 = (0..keys.len())
            .map(|i| {
                let ([x0, y0], [x1, y1]) = (point(keys[i]), point(keys[next(i)]));
                f64::from(x0) * f64::from(y1) - f64::from(x1) * f64::from(y0)
            })
            .sum();
        // No area (or no number) covers nothing.
        if keys.len() < 3 || !double_area.is_finite() || double_area == 0.0 {
            continue;
        }
        if double_area < 0.0 {
            keys.reverse();
        }
        for i in 0..keys.len() {
            let (from, to) = (keys[i], keys[(i + 1) % keys.len()]);
            if let Some(back) = edges.get_mut(&to) {
                if let Some(at) = back.iter().position(|&end| end == from) {
                    back.swap_remove(at);
                    continue;
                }
            }
            edges.entry(from).or_default().push(to);
            starts.push(from);
        }
    }
    // As many edges leave a point as reach it, so a walk always comes back.
    let mut rings = Vec::new();
    for start in starts {
        while let Some(mut at) = edges.get_mut(&start).and_then(Vec::pop) {
            let mut ring = vec![point(start)];
            while at != start {
                ring.push(point(at));
                let Some(to) = edges.get_mut(&at).and_then(Vec::pop) else {
                    break;
                };
                at = to;
            }
            rings.push(ring);
        }
    }
    rings
}

/// A polyline's points (NaN between its pieces, which run either way along
/// it) as spans: three or more points from one vertex `keys` to another on
/// one circle as that arc's curve, any other chord as a straight span. A
/// piece starts where the span before it does not end. `None` when no piece
/// curves.
fn polyline_spans(points: &[glam::DVec2], keys: &[glam::DVec2]) -> Option<Vec<[glam::DVec2; 4]>> {
    use glam::DVec2;
    // A point without its low residual is a float away from the vertex.
    let tolerance = |p: DVec2| 4.0 * f64::from(f32::EPSILON) * (1.0 + p.length());
    let mut keys = keys.to_vec();
    keys.sort_by(|a, b| a.x.total_cmp(&b.x));
    let key = |p: DVec2| {
        let tol = tolerance(p);
        let first = keys.partition_point(|k| k.x < p.x - tol);
        keys[first..]
            .iter()
            .take_while(|k| k.x <= p.x + tol)
            .any(|k| p.distance(*k) <= tol)
    };
    let mut curved = false;
    let mut spans = Vec::new();
    for run in points.split(|point| !point.is_finite()) {
        let vertex: Vec<bool> = run.iter().map(|&point| key(point)).collect();
        let mut start = 0;
        for end in 1..run.len() {
            if !(vertex[end] || end + 1 == run.len()) {
                continue;
            }
            let piece = &run[start..=end];
            let arc = (piece.len() >= 3 && vertex[start] && vertex[end])
                .then(|| circle_beziers(piece))
                .flatten();
            match arc {
                Some(arc) => {
                    curved = true;
                    spans.extend(arc);
                }
                None => {
                    spans.extend(piece.windows(2).map(|chord| straight_span(chord[0], chord[1])))
                }
            }
            start = end;
        }
    }
    curved.then_some(spans)
}

/// Pen-up separated arcs as spans, one curve per arc; a run no circle fits
/// keeps its chords. `None` when no run curves.
fn arc_run_spans(points: &[glam::DVec2]) -> Option<Vec<[glam::DVec2; 4]>> {
    let mut curved = false;
    let mut spans = Vec::new();
    for run in points.split(|point| !point.is_finite()) {
        if let Some(arc) = circle_beziers(run) {
            curved = true;
            spans.extend(arc);
        } else {
            spans.extend(run.windows(2).map(|chord| straight_span(chord[0], chord[1])));
        }
    }
    curved.then_some(spans)
}

fn straight_span(p: glam::DVec2, q: glam::DVec2) -> [glam::DVec2; 4] {
    [p, p.lerp(q, 1.0 / 3.0), p.lerp(q, 2.0 / 3.0), q]
}

/// Chords sampled from a smooth curve (a spline or an ellipse tessellated for
/// the screen, at most 7.5° a step) as cubic Bézier spans through the same
/// points (#3526). A vertex turning more than 8° is a corner and stays one;
/// a chord leaving a run of smooth vertices curves only when it is at most
/// twice as long as its neighbour in the run, so a line meeting a curve stays
/// straight. So does a line between two curves: a chord over four times as long
/// as both its neighbours. Straight chords come back as straight spans. `None`
/// when nothing curves.
fn smooth_spans(points: &[glam::DVec2]) -> Option<Vec<[glam::DVec2; 4]>> {
    use glam::DVec2;
    const MAX_TURN: f64 = 8.0 * std::f64::consts::PI / 180.0;
    let n = points.len();
    if n < 3 {
        return None;
    }
    let dir = |i: usize| (points[i + 1] - points[i]).normalize_or_zero();
    let tangent: Vec<Option<DVec2>> = (0..n)
        .map(|i| {
            if i == 0 || i + 1 == n {
                return None;
            }
            let (a, b) = (dir(i - 1), dir(i));
            (a != DVec2::ZERO && b != DVec2::ZERO && a.angle_to(b).abs() <= MAX_TURN)
                .then(|| (a + b).normalize())
        })
        .collect();
    let length = |i: usize| points[i].distance(points[i + 1]);
    // The end tangent of a parabola through the run: the inner one mirrored
    // in the chord.
    let mirror = |t: DVec2, d: DVec2| (2.0 * t.dot(d) * d - t).normalize_or_zero();
    let mut curved = false;
    let spans = (0..n - 1)
        .map(|i| {
            let (p, q, len, d) = (points[i], points[i + 1], length(i), dir(i));
            let ends = match (tangent[i], tangent[i + 1]) {
                (Some(_), Some(_))
                    if len > 4.0 * length(i - 1) && len > 4.0 * length(i + 1) =>
                {
                    None
                }
                (Some(a), Some(b)) => Some((a, b)),
                (Some(a), None) if len <= 2.0 * length(i - 1) => Some((a, mirror(a, d))),
                (None, Some(b)) if len <= 2.0 * length(i + 1) => Some((mirror(b, d), b)),
                _ => None,
            };
            let Some((t0, t1)) = ends else {
                return [p, p.lerp(q, 1.0 / 3.0), p.lerp(q, 2.0 / 3.0), q];
            };
            curved = true;
            [p, p + t0 * len / 3.0, q - t1 * len / 3.0, q]
        })
        .collect();
    curved.then_some(spans)
}

/// The one circle through `points`, turning one way at most once round it:
/// `(centre, radius, start angle, signed sweep)`.
fn fit_circle(points: &[glam::DVec2]) -> Option<(glam::DVec2, f64, f64, f64)> {
    use glam::DVec2;
    let n = points.len();
    if n < 3 {
        return None;
    }
    let (a, b, c) = (points[0], points[n / 3], points[2 * n / 3]);
    let (ab, ac) = (b - a, c - a);
    let det = 2.0 * ab.perp_dot(ac);
    if det.abs() <= f64::EPSILON * ab.length_squared().max(ac.length_squared()) {
        return None;
    }
    let center = a + DVec2::new(
        ac.y * ab.length_squared() - ab.y * ac.length_squared(),
        ab.x * ac.length_squared() - ac.x * ab.length_squared(),
    ) / det;
    let radius = center.distance(a);
    // Tolerances follow the run's own size: against the radius alone, a run
    // of nearly collinear points fits a huge circle whose arc leaves the
    // boundary far behind (#3611).
    let span = points.iter().map(|point| point.distance(a)).fold(0.0, f64::max);
    let tolerance = radius.min(span) * 1.0e-3;
    if radius > span * 1.0e3
        || points
            .iter()
            .any(|point| (point.distance(center) - radius).abs() > tolerance)
    {
        return None;
    }
    // The points turn one way round the centre, at most once.
    let mut sweep = 0.0;
    for pair in points.windows(2) {
        let turn = (pair[0] - center).angle_to(pair[1] - center);
        if turn.abs() >= std::f64::consts::PI || turn * sweep < 0.0 {
            return None;
        }
        sweep += turn;
    }
    if sweep == 0.0 || sweep.abs() > std::f64::consts::TAU + 1.0e-6 {
        return None;
    }
    Some((center, radius, (a - center).to_angle(), sweep))
}

/// Points on one circle as cubic Bézier spans of at most a quarter turn.
fn circle_beziers(points: &[glam::DVec2]) -> Option<Vec<[glam::DVec2; 4]>> {
    use glam::DVec2;
    let (center, radius, start, sweep) = fit_circle(points)?;
    // A full turn sums to a hair over 2π; that is still four quarters.
    let pieces = (sweep.abs() / std::f64::consts::FRAC_PI_2 - 1.0e-9)
        .ceil()
        .max(1.0) as usize;
    let step = sweep / pieces as f64;
    let handle = 4.0 / 3.0 * (step / 4.0).tan();
    let at = |t: f64| center + radius * DVec2::from_angle(t);
    let tangent = |t: f64| radius * DVec2::from_angle(t).perp();
    Some(
        (0..pieces)
            .map(|piece| {
                let (t0, t1) = (
                    start + step * piece as f64,
                    start + step * (piece + 1) as f64,
                );
                [
                    at(t0),
                    at(t0) + handle * tangent(t0),
                    at(t1) - handle * tangent(t1),
                    at(t1),
                ]
            })
            .collect(),
    )
}

/// Index ranges `start..=end` of a fill ring whose points walk one circle —
/// the arcs of a hatch boundary, sampled into chords when it was built
/// (#3076). A run is at least four points turning under 20° a step, so the
/// corners of a rectangle or hexagon on a common circle stay corners.
// ponytail: a regular polygon of 18+ sides plots round; carry the boundary
// edges through the viewport projection if that ever matters.
fn ring_arc_runs(ring: &[glam::DVec2]) -> Vec<(usize, usize)> {
    const MAX_STEP: f64 = 20.0 * std::f64::consts::PI / 180.0;
    let mut runs = Vec::new();
    let mut start = 0;
    while start + 3 < ring.len() {
        let Some((center, radius, _, sweep)) = fit_circle(&ring[start..start + 3]) else {
            start += 1;
            continue;
        };
        // Chords sampled off one arc are all about one length; a long side
        // between two rounded corners is straight, however well it fits a
        // circle through the corners' end points (#3749).
        let step = ring[start].distance(ring[start + 1]);
        let mut end = start;
        while end + 1 < ring.len() {
            let next = ring[end + 1];
            let turn = (ring[end] - center).angle_to(next - center);
            let chord = ring[end].distance(next);
            if chord > 4.0 * step
                || 4.0 * chord < step
                || (next.distance(center) - radius).abs()
                > radius.min(ring[start].distance(next)) * 1.0e-3
                || turn * sweep <= 0.0
                || turn.abs() > MAX_STEP
            {
                break;
            }
            end += 1;
        }
        if end - start >= 3 && fit_circle(&ring[start..=end]).is_some() {
            runs.push((start, end));
            start = end;
        } else {
            start += 1;
        }
    }
    runs
}

/// A fill ring as a path of `(point, is_control_point)`: the chords it holds,
/// with every arc run among them replaced by its Bézier spans.
pub fn curved_ring(ring: &[glam::DVec2]) -> Vec<(glam::DVec2, bool)> {
    let mut path = Vec::with_capacity(ring.len());
    let Some(&first) = ring.first() else {
        return path;
    };
    path.push((first, false));
    // The chords from the point already on the path; a spline among them is
    // drawn as its curve (#3526).
    let chords = |path: &mut Vec<(glam::DVec2, bool)>, run: &[glam::DVec2]| match smooth_spans(run) {
        Some(spans) => {
            for [_, c1, c2, point] in spans {
                path.extend([(c1, true), (c2, true), (point, false)]);
            }
        }
        None => path.extend(run.iter().skip(1).map(|&point| (point, false))),
    };
    let mut from = 0;
    for (start, end) in ring_arc_runs(ring) {
        chords(&mut path, &ring[from..=start]);
        for [_, c1, c2, point] in circle_beziers(&ring[start..=end]).unwrap_or_default() {
            path.extend([(c1, true), (c2, true), (point, false)]);
        }
        from = end;
    }
    chords(&mut path, &ring[from..]);
    path
}

/// A gradient fill between the two colours it plots in, for a format that has
/// no shading of the fill's own shape.
pub struct GradientRun {
    pub frame: GradientBox,
    pub contours: GradientContours,
    kind: GradientKind,
    invert: bool,
    shift: f32,
    colors: [[f32; 3]; 2],
}

impl GradientRun {
    /// `None` for a fill that is no gradient or has no frame to run across.
    pub fn of(hatch: &HatchModel, colors: [[f32; 3]; 2]) -> Option<Self> {
        let HatchPattern::Gradient { angle_deg, kind, invert, shift, .. } = hatch.pattern else {
            return None;
        };
        let frame = hatch.gradient_box(angle_deg)?;
        let contours = frame.contours(kind, shift);
        Some(Self { frame, contours, kind, invert, shift, colors })
    }

    /// The colour at `share` of the way over the contours.
    pub fn color(&self, share: f64) -> [f32; 3] {
        let second = self.kind.blend(self.invert, self.shift, share) as f32;
        let [from, to] = self.colors;
        std::array::from_fn(|i| from[i] + (to[i] - from[i]) * second)
    }

    /// The fill as areas of one colour, for a plot at `scale`: each a convex
    /// polygon in the `u` and `w` of the frame that lies on the one before
    /// it, the first on the whole frame. They are as many as the colours can
    /// tell apart and the paper can show.
    pub fn steps(&self, scale: f64) -> Vec<(Vec<[f64; 2]>, [f32; 3])> {
        const MOST: f64 = 128.0;
        const FINEST_MM: f64 = 0.15;
        let [from, to] = self.colors;
        let apart = from.iter().zip(to).map(|(a, b)| (a - b).abs() * 255.0).fold(0.0, f32::max);
        let shown = self.contours.length() * scale / FINEST_MM;
        let count = shown.min(apart as f64).clamp(1.0, MOST).ceil() as usize;
        // Arcs bulge a little past the frame, which their points give.
        let extent = 1.1 * self.frame.half_u.max(self.frame.half_w);
        let whole = vec![[-extent, -extent], [extent, -extent], [extent, extent], [-extent, extent]];
        std::iter::once((whole, self.color(if count > 1 { 0.0 } else { 0.5 })))
            .chain((1..count).map(|step| {
                let outline = self.contours.past(step as f64 / count as f64, extent);
                (outline, self.color(step as f64 / (count - 1) as f64))
            }))
            .collect()
    }
}

/// The hatch with each arc run of its boundary resampled at one degree, so
/// plotted pattern lines end on the curve rather than on its chords.
pub fn hatch_with_fine_arcs(hatch: &HatchModel) -> Option<HatchModel> {
    use glam::DVec2;
    let origin = DVec2::from(hatch.world_origin);
    let mut boundary = Vec::with_capacity(hatch.boundary.len());
    let mut changed = false;
    for ring in hatch.boundary.split(|p| p[0].is_nan() || p[1].is_nan()) {
        if !boundary.is_empty() {
            boundary.push([f32::NAN, f32::NAN]);
        }
        let points: Vec<DVec2> =
            ring.iter().map(|&[x, y]| DVec2::new(x as f64, y as f64) + origin).collect();
        let mut next = 0;
        for (start, end) in ring_arc_runs(&points) {
            let (center, radius, from, sweep) = fit_circle(&points[start..=end])?;
            boundary.extend_from_slice(&ring[next..start]);
            let steps = (sweep.abs().to_degrees().ceil() as usize).max(1);
            boundary.extend((0..steps).map(|step| {
                let point = center
                    + radius * DVec2::from_angle(from + sweep * step as f64 / steps as f64)
                    - origin;
                [point.x as f32, point.y as f32]
            }));
            next = end;
            changed = true;
        }
        boundary.extend_from_slice(&ring[next..]);
    }
    changed.then(|| HatchModel {
        boundary: std::sync::Arc::new(boundary),
        ..hatch.clone()
    })
}

#[cfg(test)]
mod tests {
    /// Shared edges go, the way round of a piece does not matter, and a hole
    /// runs against the outside so a nonzero fill leaves it open.
    #[test]
    fn merged_pieces_leave_only_the_outline() {
        let outline = |pieces: &[&[[f32; 2]]]| super::merged_outline(pieces.iter().copied());
        let area = |ring: &[[f32; 2]]| -> f32 {
            (0..ring.len())
                .map(|i| {
                    let ([x0, y0], [x1, y1]) = (ring[i], ring[(i + 1) % ring.len()]);
                    (x0 * y1 - x1 * y0) / 2.0
                })
                .sum()
        };
        // A frame of four quads round a hole, two of them clockwise.
        let (a, b, c, d) = ([0.0, 0.0], [9.0, 0.0], [9.0, 9.0], [0.0, 9.0]);
        let (e, f, g, h) = ([3.0, 3.0], [6.0, 3.0], [6.0, 6.0], [3.0, 6.0]);
        let rings = outline(&[&[a, b, f, e], &[b, f, g, c], &[c, d, h, g], &[d, h, e, a]]);
        let mut areas: Vec<f32> = rings.iter().map(|ring| area(ring)).collect();
        areas.sort_by(f32::total_cmp);
        assert_eq!(areas, [-9.0, 81.0], "{rings:?}");
        assert!(rings.iter().all(|ring| ring.len() == 4), "{rings:?}");
        // Pieces apart stay apart; one without area or with no number goes.
        let far = [[20.0, 0.0], [29.0, 0.0], [29.0, 9.0]];
        let flat = [[0.0, 0.0], [4.0, 0.0], [8.0, 0.0]];
        let nan = [[0.0, 0.0], [f32::NAN, 0.0], [8.0, 3.0]];
        let rings = outline(&[&[a, b, c], &far, &flat, &nan]);
        assert_eq!(rings.len(), 2, "{rings:?}");
        // The same piece twice covers what it covers once: both keep their
        // direction, so the fill stays whole.
        let twice = outline(&[&[a, b, c], &[c, b, a]]);
        assert!(!twice.is_empty() && twice.iter().all(|ring| area(ring) > 0.0));
    }

    #[test]
    fn parse_dpi_blank_is_unset_and_typed_values_are_kept() {
        assert_eq!(super::parse_dpi(""), None);
        assert_eq!(super::parse_dpi("  "), None);
        assert_eq!(super::parse_dpi("0"), None);
        assert_eq!(super::parse_dpi("abc"), None);
        assert_eq!(super::parse_dpi(" 600 "), Some(600));
        assert_eq!(super::parse_dpi("2400"), Some(2400));
        assert_eq!(super::parse_dpi("600.0"), Some(600));
        assert_eq!(super::parse_dpi("1200,4"), Some(1200));
        assert_eq!(super::parse_dpi("1,200"), Some(1200));
    }

    use crate::scene::model::wire_model::TangentGeom;
    use crate::scene::WireModel;

    fn arc_wire(sweep: f64, segments: usize) -> WireModel {
        let (center, radius) = ([1000.0, 2000.0], 5.0);
        WireModel {
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: (0..=segments)
                    .map(|i| {
                        let t = 0.3 + sweep * i as f64 / segments as f64;
                        let x = center[0] + radius * t.cos();
                        let y = center[1] + radius * t.sin();
                        [x as f32, y as f32, 0.0]
                    })
                    .collect(),
                extras: crate::scene::model::wire_model::WireExtras {
                    tangent_geoms: vec![TangentGeom::Circle {
                        center: [1000.0, 2000.0, 0.0],
                        radius: 5.0,
                    }],
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn circles_and_arcs_plot_as_curves() {
        for sweep in [1.0, -2.5, std::f64::consts::TAU] {
            let spans = super::wire_arc_beziers(&arc_wire(sweep, 48), 1.0).unwrap();
            assert_eq!(
                spans.len(),
                (sweep.abs() / std::f64::consts::FRAC_PI_2).ceil() as usize
            );
            let center = glam::DVec2::new(1000.0, 2000.0);
            for [p0, c1, c2, p3] in &spans {
                // The curve's midpoint lies on the circle.
                let mid = (*p0 + 3.0 * *c1 + 3.0 * *c2 + *p3) / 8.0;
                assert!((mid.distance(center) - 5.0).abs() < 1.0e-3, "{sweep}");
            }
            let end = 0.3 + sweep;
            let last = spans.last().unwrap()[3];
            assert!(last.distance(center + 5.0 * glam::DVec2::from_angle(end)) < 1.0e-3);
        }
        // A wire that is not a circle or arc keeps its chords.
        let mut polygon = arc_wire(std::f64::consts::TAU, 6);
        polygon.clear_tangent_geometry();
        assert!(super::wire_arc_beziers(&polygon, 1.0).is_none());
    }

    /// Points of the edges of `corners`, pen-up between them, and the width at
    /// each point.
    fn band_wire(corners: &[[f32; 2]], closed: bool, width: impl Fn(usize) -> f32) -> WireModel {
        let mut points = Vec::new();
        let mut widths = Vec::new();
        let edges = if closed { corners.len() } else { corners.len() - 1 };
        for i in 0..edges {
            let (p, q) = (corners[i], corners[(i + 1) % corners.len()]);
            points.extend([[p[0], p[1], 0.0], [q[0], q[1], 0.0], [f32::NAN; 3]]);
            widths.extend([width(i), width((i + 1) % corners.len()), 0.0]);
        }
        let taper = widths.iter().step_by(3).any(|w| *w != widths[0]);
        WireModel {
            world_width: 2.0,
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: points.into(),
                extras: crate::scene::model::wire_model::WireExtras {
                    taper_widths: if taper { widths } else { Vec::new() },
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    const SQUARE: [[f32; 2]; 4] = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];

    #[test]
    fn a_closed_band_is_one_closed_path() {
        let paths = super::band_paths(&band_wire(&SQUARE, true, |_| 2.0), 1.0);
        assert_eq!(paths.len(), 1);
        assert!(paths[0].closed);
        // The fourth edge is the close itself.
        assert_eq!(paths[0].steps.len(), 3);
        let open = super::band_paths(&band_wire(&SQUARE, false, |_| 2.0), 1.0);
        assert_eq!((open.len(), open[0].closed, open[0].steps.len()), (1, false, 3));
    }

    #[test]
    fn a_tapered_band_is_mitred_where_the_widths_agree() {
        // No width at the first corner only.
        let width = |i: usize| if i == 0 { 0.0 } else { 2.0 };
        let wire = band_wire(&SQUARE, true, width);
        let pieces = super::taper_pieces(&wire, 1.0, 1.0, 0.1, None);
        let quads: Vec<_> = pieces
            .iter()
            .filter_map(|piece| match piece {
                super::TaperPiece::Quad(quad) => Some(quad),
                super::TaperPiece::Line(..) => None,
            })
            .collect();
        assert_eq!(quads.len(), 4);
        let has = |x: f64, y: f64| {
            quads
                .iter()
                .filter(|quad| quad.iter().any(|p| p.distance(glam::DVec2::new(x, y)) < 1e-4))
                .count()
        };
        // The outer corner belongs to both edges that meet there.
        assert_eq!(has(11.0, 11.0), 2);
        assert_eq!(has(-1.0, 11.0), 2);
        assert_eq!(has(0.0, 0.0), 2);
    }

    /// An arrow with dashes: its shaft in lines, and its head in areas that narrow to the
    /// tip. A plot drew it solid, or in dashes all as wide as the head.
    #[test]
    fn a_tapered_band_is_cut_into_its_dashes() {
        let mut wire = band_wire(&[[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]], false, |_| 0.0);
        wire.taper_widths = vec![0.0, 0.0, 0.0, 2.0, 0.0, 0.0];
        wire.set_dash_pattern(3.0, [2.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let (mut lines, mut quads, mut drawn) = (0, 0, 0.0);
        for piece in super::taper_pieces(&wire, 1.0, 10.0, 0.1, None) {
            let (from, to) = match piece {
                super::TaperPiece::Line(a, b) => {
                    lines += 1;
                    assert!(a.x < b.x && b.x < 10.0 + 1e-4 && a.y == 0.0 && b.y == 0.0);
                    (a.x, b.x)
                }
                super::TaperPiece::Quad([a, b, c, d]) => {
                    quads += 1;
                    for corner in [a, b, c, d] {
                        assert!((corner.y.abs() - (20.0 - corner.x) * 0.1).abs() < 1e-4, "{corner}");
                    }
                    (a.x, b.x)
                }
            };
            assert!(to - from < 2.6, "a dash from {from} to {to}");
            drawn += to - from;
        }
        assert!(lines >= 3 && quads >= 3, "{lines} lines and {quads} areas");
        assert!((12.0..16.0).contains(&drawn), "{drawn} of 20 is drawn");
        // On a paper where no pen tells the dashes apart it is solid.
        assert_eq!(super::taper_pieces(&wire, 1.0, 0.001, 0.1, None).len(), 2);
    }

    #[test]
    fn polyline_arcs_plot_as_curves_between_vertices() {
        use glam::DVec2;
        // A half circle from (10,0) to (-10,0), a pen-up, then a line back
        // drawn the other way, as a polyline's wire holds them (#5488).
        let mut points: Vec<DVec2> = (0..=12)
            .map(|i| 10.0 * DVec2::from_angle(std::f64::consts::PI * i as f64 / 12.0))
            .collect();
        points.extend([DVec2::NAN, DVec2::new(10.0, 0.0), DVec2::new(-10.0, 0.0)]);
        let keys = [DVec2::new(10.0, 0.0), DVec2::new(-10.0, 0.0)];
        let spans = super::polyline_spans(&points, &keys).unwrap();
        // Two quarter turns, then the line as one straight span.
        assert_eq!(spans.len(), 3);
        assert!(spans[1][3].distance(spans[2][0]) > 1.0);
        // Without its vertices among the points (a regular polygon) nothing
        // curves.
        assert!(super::polyline_spans(&points[..13], &[DVec2::new(0.0, 99.0)]).is_none());
    }

    /// A polyline's arcs reach the plot as one wire, without the vertices.
    #[test]
    fn a_wire_of_several_arcs_plots_each_as_its_curve() {
        let (one, other) = (arc_wire(2.0, 16), arc_wire(-1.0, 16));
        let mut wire = one.clone();
        let mut points: Vec<[f32; 3]> = one.points.iter().copied().collect();
        points.push([f32::NAN; 3]);
        points.extend(other.points.iter().map(|p| [p[0] + 50.0, p[1], p[2]]));
        wire.points = points.into();
        let arc = |x: f64| TangentGeom::Arc {
            center: [x, 2000.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 5.0,
            start_angle: 0.0,
            end_angle: 1.0,
        };
        wire.set_tangent_geoms(vec![arc(1000.0), arc(1050.0)]);
        // Two spans of at most a quarter turn, then one.
        let spans = super::wire_arc_beziers(&wire, 1.0).expect("arcs are curves");
        assert_eq!(spans.len(), 3);
        for (span, x) in spans.iter().zip([1000.0, 1000.0, 1050.0]) {
            let mid = (span[0] + 3.0 * span[1] + 3.0 * span[2] + span[3]) / 8.0;
            assert!((mid.distance(glam::DVec2::new(x, 2000.0)) - 5.0).abs() < 1e-3);
        }
        wire.world_width = 1.0;
        let paths = super::band_paths(&wire, 1.0);
        assert_eq!(paths.iter().map(|path| path.steps.len()).collect::<Vec<_>>(), [2, 1]);
        assert!(paths.iter().flat_map(|path| &path.steps).all(|step| step.0.is_some()));
    }

    /// The wires a wide polyline reaches the plot as, from the drawing.
    fn polyline_wires(vertices: &[([f64; 2], f64)], closed: bool) -> Vec<super::PlotWire> {
        use document::{entities::LwVertex, types::Vector2, EntityType, LwPolyline};
        let mut document = document::Document::new();
        let mut pline = LwPolyline::new();
        pline.constant_width = 2.0;
        pline.is_closed = closed;
        for &([x, y], bulge) in vertices {
            let mut vertex = LwVertex::new(Vector2::new(x, y));
            vertex.bulge = bulge;
            pline.vertices.push(vertex);
        }
        document.add_entity(EntityType::LwPolyline(pline)).expect("the polyline is added");
        let mut scene = crate::scene::Scene::new();
        scene.session.document = document;
        scene
            .entity_wires()
            .iter()
            .map(|wire| super::PlotWire { wire: wire.clone(), draw_depth: 0.0 })
            .collect()
    }

    /// The straight sides and the arcs of a wide slot are wires of their own;
    /// stroked apart, they leave a hairline where they meet.
    #[test]
    fn a_wide_slot_is_one_closed_path() {
        for bulge in [1.0, -1.0] {
            let y = 10.0 * bulge;
            let slot = [([0.0, 0.0], 0.0), ([40.0, 0.0], bulge), ([40.0, y], 0.0), ([0.0, y], bulge)];
            let wires = polyline_wires(&slot, true);
            assert!(wires.len() > 1, "the screen draws its lines and arcs apart");
            let joined = super::join_bands(&wires);
            assert_eq!(joined.len(), 1);
            let paths = super::band_paths(&joined[0], 1000.0);
            assert_eq!(paths.len(), 1);
            assert!(paths[0].closed);
            let curves = paths[0].steps.iter().filter(|step| step.0.is_some()).count();
            assert_eq!(curves, 4, "each half turn is two curves");
        }
    }

    /// A turn at an arc keeps the bevel the screen draws, one between two lines
    /// its mitre, the closing one too.
    #[test]
    fn only_smooth_joints_of_arcs_are_joined() {
        // Up, along, a half disc bulging right off a line going right, back.
        let shape = [([0.0, 0.0], 0.0), ([0.0, 20.0], 0.0), ([30.0, 20.0], -1.0), ([30.0, 0.0], 0.0)];
        let wires = polyline_wires(&shape, true);
        let joined = super::join_bands(&wires);
        let paths = super::band_paths(&joined[0], 1000.0);
        // The half disc leaves the lines smoothly here: one path, all closed.
        assert_eq!((paths.len(), paths[0].closed), (1, true));

        let notched = [([0.0, 0.0], 0.0), ([0.0, 20.0], 0.0), ([30.0, 20.0], -0.4), ([30.0, 0.0], 0.0)];
        let wires = polyline_wires(&notched, true);
        let joined = super::join_bands(&wires);
        let paths = super::band_paths(&joined[0], 1000.0);
        assert_eq!(paths.len(), 2, "the arc, and the three lines");
        assert!(paths.iter().all(|path| !path.closed));
        assert!(paths.iter().any(|path| path.steps.len() == 3 && path.steps.iter().all(|s| s.0.is_none())));
    }

    #[test]
    fn bands_of_other_entities_stay_apart() {
        let slot = [([0.0, 0.0], 0.0), ([40.0, 0.0], 1.0), ([40.0, 10.0], 0.0), ([0.0, 10.0], 1.0)];
        let mut wires = polyline_wires(&slot, true);
        let count = wires.len();
        for (index, wire) in wires.iter_mut().enumerate() {
            wire.wire.color[0] = index as f32 / 8.0;
        }
        assert_eq!(super::join_bands(&wires).len(), count);
    }

    #[test]
    fn hatch_ring_arcs_plot_as_curves() {
        use glam::DVec2;
        // A half disc: the diameter, then the arc back sampled at 7.5°.
        let mut ring: Vec<DVec2> = (0..=24)
            .map(|i| 10.0 * DVec2::from_angle(std::f64::consts::PI * i as f64 / 24.0))
            .collect();
        ring.insert(0, DVec2::new(-10.0, 0.0));
        let path = super::curved_ring(&ring);
        assert_eq!(path.iter().filter(|(_, control)| *control).count(), 4);
        assert!(path.last().unwrap().0.distance(ring[25]) < 1.0e-9);
        // A rectangle keeps its corners.
        let square = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]]
            .map(DVec2::from);
        assert!(super::curved_ring(&square).iter().all(|(_, control)| !control));
        // A slightly bowed side and the corner after it stay chords: fitted
        // to a huge circle, the run took the corner in and its arc ended 3
        // units off it (#3611).
        let bowed = [[0.0, 0.0], [10.0, 0.001], [20.0, 0.0015], [30.0, 0.001], [40.0, 0.0]]
            .into_iter()
            .chain([[41.0, -3.0], [0.0, -3.0]])
            .map(DVec2::from)
            .collect::<Vec<_>>();
        assert!(super::ring_arc_runs(&bowed).is_empty());
        // A rectangle with corners rounded in 7.5° chords: each long side
        // stays a chord, not an arc through two corners that bows out
        // (#3749).
        let mut rounded = Vec::new();
        let corners = [
            ([29.5, 0.5], -90.0),
            ([29.5, 24.5], 0.0),
            ([0.5, 24.5], 90.0),
            ([0.5, 0.5], 180.0),
        ];
        for (corner, from) in corners {
            for step in 0..=12 {
                let angle = f64::to_radians(from + 7.5 * step as f64);
                rounded.push(DVec2::from(corner) + 0.5 * DVec2::from_angle(angle));
            }
        }
        rounded.push(rounded[0]);
        assert_eq!(super::ring_arc_runs(&rounded).len(), 4);
        assert!(super::curved_ring(&rounded)
            .iter()
            .all(|(p, _)| (-0.01..=30.01).contains(&p.x) && (-0.01..=25.01).contains(&p.y)));
    }

    /// A steel section filled up to its fillets: the 204 long web between two
    /// of them, each corner under 8°, bowed out by over 2 units.
    #[test]
    fn a_long_edge_between_two_fillets_stays_straight() {
        use glam::DVec2;
        // Unevenly sampled fillets, so no arc run takes them.
        let fillet = [[0.0, 14.0], [7.0, 14.0], [10.2, 13.6], [13.3, 12.4], [16.9, 9.9], [18.9, 7.3]]
            .into_iter()
            .chain([[20.3, 4.4], [20.6, 3.2], [21.0, 0.0]]);
        let mirrored = fillet.clone().rev().map(|[x, y]| [x, -204.0 - y]);
        let ring: Vec<DVec2> = fillet
            .chain(mirrored)
            .chain([[31.0, -218.0], [31.0, 28.0], [0.0, 28.0], [0.0, 14.0]])
            .map(DVec2::from)
            .collect();
        let path = super::curved_ring(&ring);
        assert!(path.iter().any(|(_, control)| *control), "the fillets stay curves");
        let web = path.iter().position(|(p, _)| *p == DVec2::new(21.0, -204.0)).unwrap();
        for (p, _) in &path[web - 3..=web] {
            assert!((p.x - 21.0).abs() < 1.0e-9, "{p} is off the web");
        }
    }

    /// Chords of uneven length off one curve, the longest at the inflection of
    /// an S, are still drawn as the curve.
    #[test]
    fn the_long_chord_of_an_s_curve_stays_curved() {
        use glam::DVec2;
        let s: Vec<DVec2> = [-3.0_f64, -2.65, -2.24, -1.73, -1.0, 1.0, 1.73, 2.24, 2.65, 3.0]
            .map(|x| DVec2::new(x, 0.02 * x * x * x))
            .to_vec();
        let spans = super::smooth_spans(&s).expect("the S is a curve");
        let [p, c, _, q] = spans[4];
        assert!((c - p).normalize().perp_dot((q - p).normalize()).abs() > 1.0e-3);
    }
}
