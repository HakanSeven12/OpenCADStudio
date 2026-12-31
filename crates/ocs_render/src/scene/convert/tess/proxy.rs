//! The wires of proxy, application and civil objects: the preview they carry
//! or the one rebuilt from their record.

use super::*;
use std::sync::Arc;
use crate::scene::convert::proxy_graphics::{
    MarkerSize, ProxyColor, ProxyMarker, ProxyStyle, ProxyText, LT_BYBLOCK, LT_BYLAYER, MARKER,
};

/// The proxy entity's own resolved style — what ByBlock primitives draw in.
#[derive(Clone, Copy)]
pub(crate) struct ProxyInherit {
    pub color: [f32; 4],
    pub aci: u8,
    pub pattern_length: f32,
    pub pattern: [f32; 8],
    pub line_weight_px: f32,
}

/// The width a preview's text is drawn with, which its alignment is taken of:
/// the advance of a TrueType one's glyphs, the reach of any other's strokes.
fn text_width(document: &document::Document, t: &convert::proxy_graphics::ProxyText) -> f64 {
    let font = t.font_name(document);
    let factor = if t.width_factor > 0.0 { t.width_factor as f32 } else { 1.0 };
    let (height, oblique) = (t.height as f32, t.oblique as f32);
    let face = crate::text::font_face::Face::resolve(&font);
    if face.is_typeface() && !crate::text::web_font::requires_shaping(&t.text) {
        let bold = t.typeface.as_ref().is_some_and(|f| f.bold);
        return crate::text::glyph_quads::layout_glyph_quads_shared(height, 0.0, factor, oblique, 1.0, &font, bold, &t.text).1.into();
    }
    let (strokes, _) = crate::scene::text::lff::tessellate_text_ex([0.0, 0.0], height, 0.0, factor, oblique, &font, &t.text);
    let (lo, hi) = strokes.iter().flatten().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
    if lo <= hi { f64::from(hi - lo) } else { 0.0 }
}

/// A text label with its font and its width factor.
type Label<'a> = (&'a ProxyText, String, f32);

/// The runs of one style, each a buffer the preview may share.
type Runs = Vec<Arc<Vec<[f64; 3]>>>;

/// What turns the primitives of one object's preview into wires.
struct ProxyPen<'a> {
    document: &'a document::Document,
    e: &'a EntityType,
    own: ProxyInherit,
    active_viewport: Option<Handle>,
    sel: bool,
    show: &'a dyn Fn([f32; 4]) -> [f32; 4],
    name: String,
}

impl ProxyPen<'_> {
    /// (colour, aci, pattern length, pattern, lineweight px) of a style.
    fn resolve(&self, style: &ProxyStyle) -> ([f32; 4], u8, f32, [f32; 8], f32) {
        let Self {
            document,
            e,
            own,
            active_viewport,
            show,
            ..
        } = *self;
        let layer_name = style
            .layer
            .and_then(|i| document.layers.iter().nth(i as usize))
            .map_or(e.common().layer.as_str(), |layer| layer.name.as_str());
        let layer =
            view::render::layer_render_style_viewport(document, layer_name, active_viewport);
        let (color, aci) = match style.color {
            ProxyColor::ByBlock => (own.color, own.aci),
            ProxyColor::ByLayer => {
                let aci = match document.layers.get(layer_name).map(|l| &l.color) {
                    Some(document::types::Color::Index(i)) => *i,
                    _ => 0,
                };
                (show(layer.color), aci)
            }
            ProxyColor::Aci(a) => (
                show(convert::tess_util::aci_to_rgba(
                    &document::types::Color::Index(a),
                )),
                a,
            ),
            ProxyColor::Rgb(r, g, b) => {
                let [r, g, b] = convert::tess_util::authored_rgb([
                    r as f32 / 255.0,
                    g as f32 / 255.0,
                    b as f32 / 255.0,
                ]);
                (show([r, g, b, 1.0]), 0)
            }
        };
        let (pattern_length, pattern) = match style.linetype {
            LT_BYBLOCK => (own.pattern_length, own.pattern),
            LT_BYLAYER => (layer.pat_len, layer.pat),
            index => document
                .line_types
                .iter()
                .filter(|lt| {
                    !lt.name.eq_ignore_ascii_case("ByLayer")
                        && !lt.name.eq_ignore_ascii_case("ByBlock")
                })
                .nth(index as usize)
                .map_or((own.pattern_length, own.pattern), |lt| {
                    view::render::resolve_pattern(
                        &document.line_types,
                        &lt.name,
                        document.header.linetype_scale as f32,
                    )
                }),
        };
        let lw_px = match style.lineweight {
            w if w >= 0 => view::render::lineweight_to_px(&document::types::LineWeight::Value(w)),
            -1 if style.layer.is_some() => layer.lw_px,
            _ => own.line_weight_px,
        };
        (color, aci, pattern_length, pattern, lw_px)
    }

    fn wire(&self, style: &ProxyStyle, lines: &[[f64; 3]], tris: Vec<[f64; 3]>) -> WireModel {
        let (color, aci, pattern_length, pattern, lw_px) = self.resolve(style);
        let (pts, pts_low) = convert::tessellate::points_to_ds(lines.iter().copied());
        let mut w = WireModel::solid(self.name.clone(), pts, color, self.sel);
        w.points_low = pts_low.into();
        let (tris, tris_low) = convert::tessellate::points_to_ds(tris);
        w.fill_tris = tris;
        w.fill_tris_low = tris_low;
        w.line_weight_px = lw_px;
        w.set_dash_pattern(pattern_length, pattern);
        w.aci = aci;
        w
    }

    /// The runs of one style in one wire.
    fn runs(&self, style: &ProxyStyle, runs: &[Arc<Vec<[f64; 3]>>]) -> Option<WireModel> {
        match runs {
            // One run draws in place: no grouping copy of the shared buffer.
            [run] => (run.len() >= 2).then(|| self.wire(style, run, Vec::new())),
            runs => {
                let cap = runs.iter().map(|run| run.len() + 1).sum::<usize>() - 1;
                let mut buf = Vec::with_capacity(cap);
                for run in runs {
                    if !buf.is_empty() {
                        buf.push([f64::NAN; 3]);
                    }
                    buf.extend_from_slice(run);
                }
                (buf.len() >= 2).then(|| self.wire(style, &buf, Vec::new()))
            }
        }
    }

    /// The glyph quads of the labels in one style.
    fn glyphs(&self, style: &ProxyStyle, labels: Vec<Label<'_>>) -> Option<WireModel> {
        let mut w = self.wire(style, &[], Vec::new());
        let (mut verts, mut searchable) = (Vec::new(), Vec::new());
        for (t, font, width) in labels {
            // The font asks for the italic face, and slants its letters itself
            // where the family lacks one.
            let bold = t.typeface.as_ref().is_some_and(|f| f.bold);
            let oblique = t.oblique as f32;
            let (quads, adv_width) = crate::text::glyph_quads::layout_glyph_quads_shared(
                t.height as f32,
                t.rotation as f32,
                width,
                oblique,
                1.0,
                &font,
                bold,
                &t.text,
            );
            let (x, y) = (-t.align[0] * adv_width as f64, -t.align[1] * t.height);
            let (sin, cos) = t.rotation.sin_cos();
            let origin = [
                t.position[0] + x * cos - y * sin,
                t.position[1] + x * sin + y * cos,
                t.position[2],
            ];
            crate::display::text_vertex::push_glyph_vertices(
                &mut verts, &quads, origin, 1.0, w.color, 0.0,
            );
            let text = crate::display::wire_model::clean_searchable_text(&t.text);
            if !text.is_empty() {
                searchable.push(crate::display::wire_model::SearchableTextRun {
                    text,
                    origin,
                    height: t.height as f32,
                    rotation: t.rotation as f32,
                    color: w.color,
                    bold,
                    font,
                    adv_width,
                    shear: oblique.tan(),
                    mirrored: false,
                });
            }
        }
        if verts.is_empty() {
            return None;
        }
        w.aabb = verts
            .iter()
            .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, v| {
                let [x, y, _] = v.pos;
                [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
            });
        w.text_verts = verts;
        w.searchable_text = searchable;
        Some(w)
    }

    /// A marker: a screen-sized one scales with the viewport about its point.
    fn marker(&self, m: &ProxyMarker) -> WireModel {
        let scale = match m.size {
            MarkerSize::Screen(_) => 1.0,
            MarkerSize::World(size) => size,
        };
        let buf: Vec<[f64; 3]> = MARKER.iter().map(|[x, y]| [m.at[0] + x * scale, m.at[1] + y * scale, m.at[2]]).collect();
        let mut w = self.wire(&m.style, &buf, Vec::new());
        if let MarkerSize::Screen(percent) = m.size {
            w.point_marker = Some(Box::new(crate::display::wire_model::PointMarker {
                origin: glam::DVec3::from_array(m.at),
                normal: glam::DVec3::Z,
                axis_x: glam::DVec3::X,
                axis_y: glam::DVec3::Y,
                viewport_percent: percent,
            }));
        }
        w
    }
}

/// The strokes and the filled triangles of a label drawn with strokes, in
/// their place.
fn stroke_label(t: &ProxyText, font: &str, width: f32) -> (Vec<Vec<[f64; 3]>>, Vec<[f64; 3]>) {
    // Lay out unrotated, shift by the alignment, then turn.
    let (strokes, text_tris) = crate::scene::text::lff::tessellate_text_ex(
        [0.0, 0.0],
        t.height as f32,
        0.0,
        width,
        t.oblique as f32,
        font,
        &t.text,
    );
    let (min_x, max_x) = strokes
        .iter()
        .flatten()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
    let shift_x = if min_x <= max_x {
        -(min_x as f64 + t.align[0] * (max_x - min_x) as f64)
    } else {
        0.0
    };
    let shift_y = -t.align[1] * t.height;
    let (sin, cos) = t.rotation.sin_cos();
    let place = |&[x, y]: &[f32; 2]| {
        let (x, y) = (x as f64 + shift_x, y as f64 + shift_y);
        [
            t.position[0] + x * cos - y * sin,
            t.position[1] + x * sin + y * cos,
            t.position[2],
        ]
    };
    let placed = strokes.iter().filter(|s| s.len() >= 2);
    (
        placed
            .map(|stroke| stroke.iter().map(place).collect())
            .collect(),
        text_tris.iter().map(place).collect(),
    )
}

/// Wires for a decoded proxy-graphics preview. Each primitive's traits
/// resolve against its sub-entity layer (ByLayer) or the proxy entity itself
/// (ByBlock); primitives sharing a style share one wire. `show` turns a colour
/// a primitive brings along into the one drawn (background, locked layer).
fn proxy_preview_wires(
    document: &document::Document,
    e: &EntityType,
    dec: &convert::proxy_graphics::Decoded,
    own: ProxyInherit,
    active_viewport: Option<Handle>,
    sel: bool,
    show: &dyn Fn([f32; 4]) -> [f32; 4],
) -> Vec<WireModel> {
    use std::collections::BTreeMap;
    if dec.is_empty() {
        return Vec::new();
    }
    let pen = ProxyPen {
        document,
        e,
        own,
        active_viewport,
        sel,
        show,
        name: e.common().handle.value().to_string(),
    };

    // Runs in the order they were emitted, each joining the one before it
    // when it has the same style. The separators between runs are inserted
    // on the join below, so a style with a single run — a civil surface's
    // whole edge set arrives as one cache-shared buffer — joins without a
    // copy.
    let mut lines: Vec<(ProxyStyle, Runs)> = Vec::new();
    let mut push_run = |style: ProxyStyle, run: Arc<Vec<[f64; 3]>>| match lines.last_mut() {
        Some((last, runs)) if *last == style => runs.push(run),
        _ => lines.push((style, vec![run])),
    };
    for poly in &dec.polylines {
        push_run(poly.style, Arc::clone(&poly.points));
    }
    // Text labels, after the lines: a TrueType one as glyph quads, like any
    // other text; the strokes of any other, and of one that needs shaping.
    let mut glyphs: BTreeMap<ProxyStyle, Vec<Label<'_>>> = BTreeMap::new();
    let mut text_fills: BTreeMap<ProxyStyle, Vec<[f64; 3]>> = BTreeMap::new();
    for t in &dec.texts {
        let font = t.font_name(document);
        let width = if t.width_factor > 0.0 {
            t.width_factor
        } else {
            1.0
        };
        let face = crate::text::font_face::Face::resolve(&font);
        if face.is_typeface() && !crate::text::web_font::requires_shaping(&t.text) {
            glyphs
                .entry(t.style)
                .or_default()
                .push((t, font, width as f32));
            continue;
        }
        let (strokes, text_tris) = stroke_label(t, &font, width as f32);
        for stroke in strokes {
            push_run(t.style, Arc::new(stroke));
        }
        if !text_tris.is_empty() {
            text_fills.entry(t.style).or_default().extend(text_tris);
        }
    }
    let mut fills: BTreeMap<ProxyStyle, Vec<[f64; 3]>> = BTreeMap::new();
    for fill in &dec.fills {
        fills
            .entry(fill.style)
            .or_default()
            .extend_from_slice(&fill.tris);
    }
    // The fills under the lines, as transparent as the object is.
    let mut wires: Vec<WireModel> = fills
        .into_iter()
        .map(|(style, tris)| {
            let mut w = pen.wire(&style, &[], tris);
            if matches!(style.color, ProxyColor::Aci(_) | ProxyColor::Rgb(..)) {
                w.color[3] = own.color[3];
            }
            w
        })
        .collect();
    wires.extend(
        lines
            .iter()
            .filter_map(|(style, runs)| pen.runs(style, runs)),
    );
    wires.extend(
        text_fills
            .into_iter()
            .map(|(style, tris)| pen.wire(&style, &[], tris)),
    );
    wires.extend(
        glyphs
            .into_iter()
            .filter_map(|(style, labels)| pen.glyphs(&style, labels)),
    );
    wires.extend(dec.markers.iter().map(|m| pen.marker(m)));
    // Each wire a rank in the object's draw order slot, in that order, so a
    // later primitive lies over an earlier one where they cross (as the
    // underlay wires do).
    let count = wires.len();
    if count > 1 {
        for (index, w) in wires.iter_mut().enumerate() {
            w.set_depth_override(Some(-0.9 + 1.8 * index as f32 / (count - 1) as f32));
        }
    }
    wires
}

/// The proxy-graphics preview an entity carries: an unsupported entity's
/// cached vector preview, or that of an application object the codec names
/// but does not draw.
fn proxy_blob(e: &EntityType) -> Option<std::borrow::Cow<'_, [u8]>> {
    match e {
        EntityType::Unknown(_) => e
            .common()
            .graphic_data
            .as_deref()
            .map(std::borrow::Cow::Borrowed),
        EntityType::Extended(entity) => match &entity.data {
            document::entities::ExtendedEntityData::Proxy(proxy) => {
                Some(std::borrow::Cow::Owned(proxy.graphics.data()))
            }
            // Toolset objects the codec names but does not draw (walls,
            // doors, windows…) still carry the preview their application
            // cached.
            data if data.toolset_record().is_some() => e
                .common()
                .graphic_data
                .as_deref()
                .map(std::borrow::Cow::Borrowed),
            _ => None,
        },
        _ => None,
    }
}

/// The wires of a proxy or application object, at the top level or as a block
/// member. `None` when `e` has no preview that draws anything, so the caller
/// goes on to its other paths.
///
/// An unsupported application-specific entity arrives as `Unknown`. Its data is
/// a private format we cannot decode — but it usually ships a proxy-graphics
/// blob, the vector preview its author cached for exactly this case. Draw it
/// when the object enabler is missing, so the entity
/// occupies its real place instead of silently disappearing.
///
/// The display cache Civil 3D saved, when it kept one, is what a Civil 3D
/// object draws, styles applied. Otherwise the cache is a placeholder (the
/// class name and a box) and the object is rebuilt from its record, styled by
/// its Civil 3D style; a class not decoded draws nothing (`Some` and empty).
pub(crate) fn proxy_wires(
    document: &document::Document,
    e: &EntityType,
    own: ProxyInherit,
    active_viewport: Option<Handle>,
    sel: bool,
    off_plan: bool,
    show: &dyn Fn([f32; 4]) -> [f32; 4],
) -> Option<Vec<WireModel>> {
    if off_plan {
        if let Some(wires) = model_wires(document, e, own, active_viewport, sel, show) {
            return Some(wires);
        }
    }
    if let Some(dec) = crate::entities::arch::decoded(e, document) {
        return Some(proxy_preview_wires(document, e, &dec, own, active_viewport, sel, show));
    }
    let blob = proxy_blob(e);
    if let EntityType::Extended(entity) = e {
        if let document::entities::ExtendedEntityData::Civil(data) = &entity.data {
            if data.civil_kind().is_some()
                && (!blob.as_deref().is_some_and(civil_drawn_cache) || crate::entities::civil::drawn_over_picture(data) || crate::entities::corridor::shown(document, data).is_some())
            {
                return Some(
                    crate::entities::civil::decoded(data, e.common().handle.value(), document)
                        .map_or_else(Vec::new, |dec| {
                            proxy_preview_wires(document, e, &dec, own, active_viewport, sel, show)
                        }),
                );
            }
        }
    }
    let dec = convert::proxy_graphics::decode(blob?.as_ref());
    let wires = proxy_preview_wires(document, e, &dec, own, active_viewport, sel, show);
    (!wires.is_empty()).then_some(wires)
}

/// The wires of an object that shows its model in a view that does not look
/// straight down; its body comes with the meshes. `None` for one that looks
/// the same in every view.
fn model_wires(
    document: &document::Document,
    e: &EntityType,
    own: ProxyInherit,
    active_viewport: Option<Handle>,
    sel: bool,
    show: &dyn Fn([f32; 4]) -> [f32; 4],
) -> Option<Vec<WireModel>> {
    use crate::entities::{arch, civil};
    use crate::scene::model::wire_model::SnapHint;
    // The corners and the middles of the edges of a body, to snap to.
    let snaps = |edges: &[[glam::DVec3; 2]], color: [f32; 4]| {
        let mut wire = WireModel::solid(e.common().handle.value().to_string(), Vec::new(), color, sel);
        let mut seen = rustc_hash::FxHashSet::default();
        for [a, b] in edges {
            for (p, hint) in [(*a, SnapHint::Vertex), (*b, SnapHint::Vertex), ((*a + *b) / 2.0, SnapHint::EdgeMidpoint)] {
                if seen.insert(p.to_array().map(f64::to_bits)) {
                    wire.snap_pts.push((p, hint));
                }
            }
        }
        wire
    };
    if let Some(edges) = arch::body_edges(e, document) {
        return Some(vec![snaps(&edges, own.color)]);
    }
    let EntityType::Extended(entity) = e else { return None };
    let document::entities::ExtendedEntityData::Civil(data) = &entity.data else { return None };
    let handle = e.common().handle.value();
    let dec = civil::model(data, handle, document)?;
    // An object known by its saved picture alone keeps it.
    if proxy_blob(e).as_deref().is_some_and(civil_drawn_cache)
        && civil::decoded(data, handle, document).is_none_or(|plan| plan.is_empty())
    {
        return None;
    }
    let color = own.color;
    let mut wires = proxy_preview_wires(document, e, &dec, own, active_viewport, sel, show);
    if wires.is_empty() {
        let mut wire = snaps(&[], color);
        wire.snap_pts = civil::part_points(data, handle, document).into_iter().map(|p| (p, SnapHint::Vertex)).collect();
        wires.push(wire);
    }
    Some(wires)
}

/// What a proxy, application or civil object draws, decoded into
/// primitives: the civil object rebuilt from its record when its cache is
/// only a placeholder, otherwise its proxy-graphics preview. `None` when it
/// draws nothing this way.
pub fn proxy_preview(
    document: &document::Document,
    e: &EntityType,
) -> Option<convert::proxy_graphics::Decoded> {
    if let Some(dec) = crate::entities::arch::decoded(e, document) {
        return Some(dec);
    }
    let blob = proxy_blob(e);
    if let EntityType::Extended(entity) = e {
        if let document::entities::ExtendedEntityData::Civil(data) = &entity.data {
            if data.civil_kind().is_some()
                && (!blob.as_deref().is_some_and(civil_drawn_cache) || crate::entities::civil::drawn_over_picture(data) || crate::entities::corridor::shown(document, data).is_some())
            {
                return crate::entities::civil::decoded(data, e.common().handle.value(), document)
                    .filter(|dec| !dec.is_empty());
            }
        }
    }
    blob.map(|blob| convert::proxy_graphics::decode(&blob))
        .filter(|dec| !dec.is_empty())
}

/// Draws the picture other programs show of the civil object `handle` again,
/// after an edit of what it is drawn from. An object without such a picture
/// is left without one, and one this program draws nothing of keeps its own.
pub fn redraw_saved_picture(document: &mut document::Document, handle: Handle) {
    let blob = |document: &document::Document| {
        let e = document.get_entity(handle)?;
        let EntityType::Extended(entity) = e else { return None };
        let document::entities::ExtendedEntityData::Civil(data) = &entity.data else { return None };
        proxy_blob(e).filter(|b| civil_drawn_cache(b.as_ref()))?;
        let mut drawn = crate::entities::civil::decoded(data, handle.value(), document).filter(|d| !d.is_empty())?;
        for t in drawn.texts.iter_mut().filter(|t| t.align != [0.0; 2]) {
            let width = text_width(document, t);
            let (x, y) = (-t.align[0] * width, -t.align[1] * t.height);
            let (sin, cos) = t.rotation.sin_cos();
            t.position[0] += x * cos - y * sin;
            t.position[1] += x * sin + y * cos;
            t.align = [0.0; 2];
        }
        convert::proxy_graphics::encode(&drawn)
    };
    if let Some(blob) = blob(document) {
        if let Some(e) = document.get_entity_mut(handle) {
            e.common_mut().graphic_data = Some(blob);
        }
    }
}

#[cfg(test)]
mod civil_proxy_tests {
    use super::*;
    use document::classes::ToolsetEntity;
    use document::entities::{EntityCommon, ExtendedEntity, ExtendedEntityData, ProxyGraphicRecord, ProxyGraphics};

    fn boxed(dxf_name: &str, placeholder: bool, document: &mut document::Document) -> EntityType {
        let mut data = Vec::new();
        let corners = [[0.0, 0.0], [1.0, 0.0], [1.0, 0.4], [0.0, 0.4], [0.0, 0.0]];
        data.extend_from_slice(&(corners.len() as u32).to_le_bytes());
        for [x, y] in corners {
            for v in [x, y, 0.0f64] {
                data.extend_from_slice(&v.to_le_bytes());
            }
        }
        let polyline = ProxyGraphicRecord::Unknown { record_type: 6, data };
        // A placeholder opens with the class name; a drawn cache with its
        // layer (record 16).
        let records = if placeholder {
            let name = document::entities::ProxyUnicodeText {
                position: document::types::Vector3::new(0.0, 0.0, 0.0),
                normal: document::types::Vector3::new(0.0, 0.0, 1.0),
                direction: document::types::Vector3::new(1.0, 0.0, 0.0),
                height: 0.2,
                width_factor: 1.0,
                oblique_angle: 0.0,
                text: dxf_name.into(),
            };
            vec![ProxyGraphicRecord::UnicodeText(name), polyline, ProxyGraphicRecord::FillOff]
        } else {
            vec![ProxyGraphicRecord::Unknown { record_type: 16, data: 0u32.to_le_bytes().to_vec() }, polyline]
        };
        arch_object(dxf_name, records, document)
    }

    /// An application object of class `dxf_name` whose saved display is
    /// `records`.
    fn arch_object(
        dxf_name: &str,
        records: Vec<ProxyGraphicRecord>,
        document: &mut document::Document,
    ) -> EntityType {
        let mut common = EntityCommon {
            handle: document.allocate_handle(),
            layer: "0".into(),
            ..Default::default()
        };
        assert!(common.set_proxy_graphics(&ProxyGraphics { records }));
        EntityType::Extended(Box::new(ExtendedEntity {
            common,
            data: ExtendedEntityData::Civil(ToolsetEntity {
                dxf_name: dxf_name.into(),
                cpp_class_name: String::new(),
                profiles: Vec::new(),
                dwg_type_code: 0,
                dwg_handle_bits: 0,
                dwg_source_version: None,
                raw_dwg_data: None,
                raw_dxf_codes: None,
                fields: Vec::new(),
                preview: Vec::new(),
            }),
        }))
    }

    fn wires(document: &document::Document, entity: &EntityType) -> Vec<WireModel> {
        tessellate_entity(
            document,
            &HashSet::default(),
            None,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            None,
            entity,
            None,
            None,
            None,
            None,
            &HashSet::default(),
            Default::default(),
        )
    }

    /// A saved display of traits alone (layer, colour, linetype) and no
    /// geometry, as Civil 3D keeps for an object that shows nothing.
    fn traits_only() -> Vec<ProxyGraphicRecord> {
        [(16u32, 0u32), (14, 7), (18, 0)]
            .into_iter()
            .map(|(record_type, value)| ProxyGraphicRecord::Unknown {
                record_type,
                data: value.to_le_bytes().to_vec(),
            })
            .collect()
    }

    /// An object whose saved display draws nothing draws nothing: no
    /// stand-in line at the origin.
    #[test]
    fn an_object_whose_saved_display_draws_nothing_draws_nothing() {
        let mut document = document::Document::new();
        for class in ["AECC_TIN_SURFACE", "AECC_SURFACE_CONTOUR_LABEL_GROUP", "AEC_WALL"] {
            let object = arch_object(class, traits_only(), &mut document);
            let drawn: Vec<_> = wires(&document, &object)
                .into_iter()
                .filter(|wire| !wire.points.is_empty())
                .map(|wire| wire.points.to_vec())
                .collect();
            assert!(drawn.is_empty(), "{class} drew {drawn:?}");
        }
    }

    /// ZOOM Extents frames the drawing, not the origin such an object marked.
    #[test]
    fn zoom_extents_leaves_out_an_object_that_draws_nothing() {
        let mut scene = crate::scene::Scene::new();
        let line = document::entities::Line::from_points(
            document::types::Vector3::new(350_000.0, 6_297_000.0, 0.0),
            document::types::Vector3::new(350_100.0, 6_297_050.0, 0.0),
        );
        scene.add_entity(EntityType::Line(line));
        let object = arch_object("AECC_TIN_SURFACE", traits_only(), &mut scene.session.document);
        scene.add_entity(object);

        let (min, _) = scene.model_space_extents().expect("the model has extents");
        assert!(
            min.x > 349_000.0 && min.y > 6_296_000.0,
            "the extents reach {min:?}, the line starts at (350000, 6297000)"
        );
    }

    /// A Civil 3D object draws the display cache Civil 3D saved, decoded
    /// class or not, but never a placeholder cache (class name and box at
    /// the origin).
    #[test]
    fn civil_drawn_cache_is_drawn_and_placeholder_is_not() {
        let mut document = document::Document::new();
        for class in ["AECC_PARCEL", "AECC_ALIGNMENT"] {
            let placeholder = boxed(class, true, &mut document);
            let drawn = boxed(class, false, &mut document);
            assert!(wires(&document, &placeholder).is_empty(), "{class}");
            assert!(wires(&document, &drawn).iter().any(|w| !w.points.is_empty()), "{class}");
        }
        let wall = boxed("AEC_WALL", true, &mut document);
        assert!(wires(&document, &wall).iter().any(|w| !w.points.is_empty()));
    }
}

#[cfg(test)]
mod proxy_wire_grouping_tests {
    use super::*;
    use crate::scene::convert::tessellate::points_to_ds;
    use std::sync::Arc;

    fn entity() -> EntityType {
        let common = document::entities::EntityCommon {
            handle: document::types::Handle::new(1),
            ..Default::default()
        };
        EntityType::Extended(Box::new(document::entities::ExtendedEntity {
            common,
            data: document::entities::ExtendedEntityData::Civil(document::classes::ToolsetEntity {
                dxf_name: "TEST".into(),
                cpp_class_name: String::new(),
                profiles: Vec::new(),
                dwg_type_code: 0,
                dwg_handle_bits: 0,
                dwg_source_version: None,
                raw_dwg_data: None,
                raw_dxf_codes: None,
                fields: Vec::new(),
                preview: Vec::new(),
            }),
        }))
    }

    fn wires_for(document: &document::Document, dec: &convert::proxy_graphics::Decoded) -> Vec<WireModel> {
        proxy_preview_wires(
            document,
            &entity(),
            dec,
            ProxyInherit {
                color: [0.0, 0.0, 0.0, 1.0],
                aci: 0,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
            },
            None,
            false,
            &|color| view::render::adapt_to_bg(color, [0.0, 0.0, 0.0, 1.0]),
        )
    }

    fn run(points: &[(f64, f64)]) -> convert::proxy_graphics::ProxyPolyline {
        convert::proxy_graphics::ProxyPolyline {
            points: Arc::new(points.iter().map(|&(x, y)| [x, y, 0.0]).collect()),
            style: convert::proxy_graphics::ProxyStyle::default(),
        }
    }

    /// A style with a single polyline draws that shared buffer in place —
    /// the same points the old grouping copy produced.
    #[test]
    fn single_run_draws_in_place() {
        let document = document::Document::new();
        let mut dec = convert::proxy_graphics::Decoded::default();
        dec.polylines.push(run(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]));
        dec.polylines.push(run(&[(2.0, 2.0), (3.0, 2.0)]));
        dec.polylines[1].style.color = convert::proxy_graphics::ProxyColor::Aci(1);
        let wires = wires_for(&document, &dec);
        assert_eq!(wires.len(), 2);
        let (want, _) = points_to_ds(dec.polylines[0].points.iter().copied());
        assert_eq!(wires[0].points, want);
        let (want_second, _) = points_to_ds(dec.polylines[1].points.iter().copied());
        assert_eq!(wires[1].points, want_second);
    }

    /// Polylines sharing a style join into one NaN-separated buffer, exactly
    /// as the per-style copy did.
    #[test]
    fn shared_styles_still_join_with_separators() {
        let document = document::Document::new();
        let mut dec = convert::proxy_graphics::Decoded::default();
        dec.polylines.push(run(&[(0.0, 0.0), (1.0, 0.0)]));
        dec.polylines.push(run(&[(2.0, 0.0), (3.0, 0.0)]));
        let wires = wires_for(&document, &dec);
        assert_eq!(wires.len(), 1);
        let mut joined = dec.polylines[0].points.as_ref().clone();
        joined.push([f64::NAN; 3]);
        joined.extend(dec.polylines[1].points.iter());
        let (want, _) = points_to_ds(joined.iter().copied());
        let bits = |v: &[[f32; 3]]| v.iter().map(|p| p.map(f32::to_bits)).collect::<Vec<_>>();
        assert_eq!(bits(&wires[0].points), bits(&want));
    }
}

#[cfg(test)]
pub(crate) mod proxy_text_tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};

    const HEIGHT: f64 = 9.0;

    /// A styled text record (38) at (`x`, 0) along `angle`, naming the
    /// typeface and the font file it is set in.
    pub(crate) fn label(
        text: &str,
        x: f64,
        angle: f64,
        typeface: &str,
        file: &str,
    ) -> (u32, Vec<u8>) {
        let mut data = Vec::new();
        let string = |data: &mut Vec<u8>, text: &str| {
            data.extend(text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
            data.resize(data.len().next_multiple_of(4), 0);
        };
        let (sin, cos) = angle.sin_cos();
        data.extend(
            [x, 0.0, 0.0, 0.0, 0.0, 1.0, cos, sin, 0.0]
                .into_iter()
                .flat_map(f64::to_le_bytes),
        );
        string(&mut data, text);
        data.extend([0; 8]); // length, raw flag
        data.extend(
            [HEIGHT, 1.0, 0.0, 1.0]
                .into_iter()
                .flat_map(f64::to_le_bytes),
        );
        data.extend([0; 20 + 16]); // style flags; bold, italic, charset, pitch
        string(&mut data, typeface);
        string(&mut data, file);
        string(&mut data, "");
        (38, data)
    }

    /// What an application object whose saved display is `records` draws.
    fn drawn(records: &[(u32, Vec<u8>)]) -> Vec<WireModel> {
        let mut body = Vec::new();
        for (kind, data) in records {
            body.extend_from_slice(&(8 + data.len() as u32).to_le_bytes());
            body.extend_from_slice(&kind.to_le_bytes());
            body.extend_from_slice(data);
        }
        let mut blob = (8 + body.len() as u32).to_le_bytes().to_vec();
        blob.extend_from_slice(&(records.len() as u32).to_le_bytes());
        blob.extend(body);
        let mut entity = EntityType::Unknown(Box::new(document::entities::UnknownEntity::new("ACME_NOTE")));
        entity.common_mut().handle = Handle::new(1);
        entity.common_mut().graphic_data = Some(blob);
        tessellate_entity(
            &document::Document::new(),
            &HashSet::default(),
            None,
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            None,
            &entity,
            None,
            None,
            None,
            None,
            &HashSet::default(),
            Default::default(),
        )
    }

    /// The family of the bundled web font, renamed (same length) so that no
    /// installed font answers to it: it has one upright regular face.
    pub(crate) fn family() -> String {
        let mut bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../web/fonts/latin.ttf"
        ))
        .expect("bundled web font");
        let wide = |text: &str| {
            text.encode_utf16()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<u8>>()
        };
        for (from, to) in [
            (b"Noto Sans".to_vec(), b"Proxytest".to_vec()),
            (wide("Noto Sans"), wide("Proxytest")),
        ] {
            while let Some(at) = bytes.windows(from.len()).position(|window| window == from) {
                bytes[at..at + to.len()].copy_from_slice(&to);
            }
        }
        crate::text::sysfont::register_font_file("ProxyText-Test.ttf", &bytes)
            .expect("a face")
            .0
    }

    /// The corners of the glyphs of `wires`, all of them filled ones.
    fn filled_glyphs(wires: &[WireModel]) -> Vec<[f64; 2]> {
        assert!(
            wires.iter().all(|wire| wire.points.is_empty()),
            "no letter is an outline"
        );
        let corners = wires.iter().flat_map(|wire| wire.text_verts.iter());
        corners
            .inspect(|corner| assert_eq!(corner.pen, 0.0, "a stroke glyph"))
            .map(|corner| [0, 1].map(|i| corner.pos[i] as f64 + corner.pos_low[i] as f64))
            .collect()
    }

    /// A label that names a TrueType face by its family alone, as well as one
    /// that names its file, is drawn in that face with filled letters, laid
    /// out and turned as a text in it is.
    #[test]
    fn a_label_is_drawn_in_the_typeface_it_names() {
        let family = family();
        for angle in [0.0, FRAC_PI_2, PI] {
            for (typeface, file) in [(family.as_str(), ""), ("", "ProxyText-Test.ttf")] {
                let drawn = filled_glyphs(&drawn(&[label("Wall 12", 5.0, angle, typeface, file)]));
                let (quads, _) = crate::text::glyph_quads::layout_glyph_quads_shared(
                    HEIGHT as f32,
                    angle as f32,
                    1.0,
                    0.0,
                    1.0,
                    &family,
                    false,
                    "Wall 12",
                );
                let expected: Vec<_> = quads.iter().flat_map(|quad| quad.corners).collect();
                assert_eq!(drawn.len(), expected.len());
                assert!(!drawn.is_empty());
                for (drawn, [x, y]) in drawn.iter().zip(expected) {
                    assert!((drawn[0] - 5.0 - x as f64).abs() < 1e-4);
                    assert!((drawn[1] - y as f64).abs() < 1e-4);
                }
            }
        }
    }

    /// The width factor and the slant of a label are kept; an italic face the
    /// family lacks is stood in for by a slant, as in an MTEXT.
    #[test]
    fn a_label_keeps_its_width_and_slant() {
        let family = family();
        let slanted = crate::text::sysfont::with_style(&family, false, true);
        let expected = |family: &str, width: f32, oblique: f32| {
            let (quads, _) = crate::text::glyph_quads::layout_glyph_quads_shared(
                HEIGHT as f32,
                0.0,
                width,
                oblique,
                1.0,
                family,
                false,
                "Wall",
            );
            quads
                .iter()
                .flat_map(|quad| quad.corners)
                .collect::<Vec<_>>()
        };
        let (kind, plain) = label("Wall", 0.0, 0.0, &family, "");
        // Position, normal and direction, the padded string, length and flag.
        let height = 72 + 12 + 8;
        let mut shaped = plain.clone();
        shaped[height + 8..height + 16].copy_from_slice(&0.8f64.to_le_bytes());
        shaped[height + 16..height + 24].copy_from_slice(&0.25f64.to_le_bytes());
        let mut italic = plain;
        italic[height + 32 + 20 + 4] = 1;
        for (data, expected) in [
            (shaped, expected(&family, 0.8, 0.25)),
            (italic, expected(&slanted, 1.0, 0.0)),
        ] {
            let drawn = filled_glyphs(&drawn(&[(kind, data)]));
            assert_eq!(drawn.len(), expected.len());
            for (drawn, [x, y]) in drawn.iter().zip(expected) {
                assert!((drawn[0] - x as f64).abs() < 1e-4 && (drawn[1] - y as f64).abs() < 1e-4);
            }
        }
    }

    /// A label in a stroke font, or in none, is still drawn as lines.
    #[test]
    fn a_label_in_a_stroke_font_stays_lines() {
        for file in ["txt.shx", ""] {
            let wires = drawn(&[label("Wall 12", 0.0, 0.0, "", file)]);
            assert!(wires.iter().any(|wire| !wire.points.is_empty()), "{file}");
            assert!(
                wires.iter().all(|wire| wire.text_verts.is_empty()),
                "{file}"
            );
        }
    }

    /// The letters lie over the area filled behind them.
    #[test]
    fn a_label_lies_over_its_mask() {
        let mut square = 4u32.to_le_bytes().to_vec();
        for [x, y] in [[0.0, 0.0], [50.0, 0.0], [50.0, 9.0], [0.0, 9.0f64]] {
            square.extend([x, y, 0.0].into_iter().flat_map(f64::to_le_bytes));
        }
        let fill_on = (20, 1u32.to_le_bytes().to_vec());
        let wires = drawn(&[
            fill_on,
            (7, square),
            label("Wall 12", 0.0, 0.0, &family(), ""),
        ]);
        let rank = |is: &dyn Fn(&WireModel) -> bool| {
            wires
                .iter()
                .find(|wire| is(wire))
                .expect("a wire")
                .depth_override()
        };
        assert!(
            rank(&|wire| !wire.fill_tris.is_empty()) < rank(&|wire| !wire.text_verts.is_empty())
        );
    }
}
