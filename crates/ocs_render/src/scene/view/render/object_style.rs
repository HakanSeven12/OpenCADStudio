//! The colour, linetype and lineweight an object draws with, by its layer and
//! the reference that holds it.

use super::*;

/// Whether a named layer is currently locked (safe from parallel tessellation).
pub(in crate::scene) fn layer_locked_by_name(document: &Document, layer: &str) -> bool {
    document
        .layers
        .get(layer)
        .is_some_and(|l| l.is_locked())
}

/// Whether an entity sits on a locked layer (via the document's layer table).
/// Document-only so it is safe from the parallel tessellation path.
pub(in crate::scene) fn layer_locked(document: &Document, e: &EntityType) -> bool {
    layer_locked_by_name(document, &e.common().layer)
}

/// Resolves the effective linetype name for an entity, falling back to the
/// layer's linetype when the entity's own linetype is "ByLayer".
pub(in crate::scene) fn linetype_name_for<'a>(
    document: &'a Document,
    e: &'a EntityType,
) -> &'a str {
    linetype_name_for_viewport(document, e, None)
}

pub(in crate::scene) fn linetype_name_for_viewport<'a>(
    document: &'a Document,
    e: &'a EntityType,
    viewport: Option<Handle>,
) -> &'a str {
    linetype_name_for_common_viewport(document, e.common(), viewport)
}

/// Returns `(entity_color, pattern_length, pattern, line_weight_px, aci)` for
/// an entity, resolving ByLayer color and linetype from the document.
pub(in crate::scene) fn render_style_for(
    document: &Document,
    e: &EntityType,
) -> ([f32; 4], f32, [f32; 8], f32, u8) {
    render_style_for_viewport(document, e, None)
}

/// A viewport layer colour override as the format packs it (code 420): the
/// top byte says what follows — 0xC3 an index colour in the low byte, 0xC2 a
/// 24-bit true colour, 0xC0 / 0xC1 ByLayer / ByBlock. A bare 24-bit value is
/// read as true colour.
pub fn layer_override_color(value: i32) -> AcadColor {
    match (value as u32) >> 24 {
        0xC0 => AcadColor::ByLayer,
        0xC1 => AcadColor::ByBlock,
        0xC3 => AcadColor::Index((value & 0xFF) as u8),
        _ => AcadColor::from_true_color_value(value),
    }
}

/// [`layer_override_color`] the other way round; `None` for a colour an
/// override cannot hold.
pub fn pack_layer_override_color(color: &AcadColor) -> Option<i32> {
    let packed = match color {
        AcadColor::Index(index) => 0xC300_0000u32 | *index as u32,
        AcadColor::Rgb { r, g, b } => {
            0xC200_0000u32 | (*r as u32) << 16 | (*g as u32) << 8 | *b as u32
        }
        _ => return None,
    };
    Some(packed as i32)
}

fn layer_linetype_for_layer<'a>(
    document: &'a Document,
    layer: Option<&'a document::tables::Layer>,
    viewport: Option<Handle>,
) -> &'a str {
    if viewport.is_some() {
        if let Some(handle) = viewport_override_for_layer(
            document,
            layer,
            viewport,
            document::objects::KnownXRecordKind::LayerViewportLinetypeOverride,
        )
        .and_then(|value| value.as_handle())
        {
            if let Some(line_type) = document
                .line_types
                .iter()
                .find(|line_type| line_type.handle == handle)
            {
                return line_type.name.as_str();
            }
        }
    }
    layer
        .map(|l| l.line_type.as_str())
        .unwrap_or("Continuous")
}

pub fn render_style_for_common_viewport(
    document: &Document,
    common: &document::entities::EntityCommon,
    viewport: Option<Handle>,
) -> ([f32; 4], f32, [f32; 8], f32, u8) {
    if crate::scene::block_construction::is_construction(common) {
        return crate::scene::block_construction::display_style();
    }
    let layer_name = &common.layer;
    let layer = document.layers.get(layer_name);
    let (entity_color, aci) = {
        let book_color = common
            .color_book_handle
            .filter(|handle| handle.is_valid())
            .and_then(|handle| document.objects.get(&handle))
            .and_then(|object| match object {
                document::objects::ObjectType::BookColor(book) => Some(&book.color),
                _ => None,
            });
        let ec = book_color.unwrap_or(&common.color);
        let viewport_color =
            (book_color.is_none() && *ec == AcadColor::ByLayer && viewport.is_some())
                .then(|| {
                    viewport_override_for_layer(
                        document,
                        layer,
                        viewport,
                        document::objects::KnownXRecordKind::LayerViewportColorOverride,
                    )
                    .and_then(|value| value.as_i32())
                    .map(layer_override_color)
                })
                .flatten();
        let resolved = if *ec == AcadColor::ByLayer {
            viewport_color
                .as_ref()
                .unwrap_or_else(|| layer.map(|l| &l.color).unwrap_or(&AcadColor::WHITE))
        } else {
            ec
        };
        let aci = match resolved {
            AcadColor::Index(i) => *i,
            _ => 0,
        };
        let [r, g, b, _] = tess_util::aci_to_rgba(resolved);
        let transparency = if common.transparency.is_by_layer() {
            let vp_trans = if viewport.is_some() {
                viewport_override_for_layer(
                    document,
                    layer,
                    viewport,
                    document::objects::KnownXRecordKind::LayerViewportAlphaOverride,
                )
                .and_then(|value| value.as_i32())
                .map(|value| document::types::Transparency::from_alpha_value(value as u32))
            } else {
                None
            };
            vp_trans
                .or_else(|| layer.map(|l| l.transparency))
                .unwrap_or(common.transparency)
        } else {
            common.transparency
        };
        let alpha = 1.0 - transparency.as_percent() as f32;
        ([r, g, b, alpha], aci)
    };

    let elt = &common.linetype;
    let lt_name = if elt.is_empty() || elt.eq_ignore_ascii_case("bylayer") {
        layer_linetype_for_layer(document, layer, viewport)
    } else {
        elt.as_str()
    };
    // Effective scale = global LTSCALE × per-entity scale (both default to 1.0).
    let lt_scale = document.header.linetype_scale as f32 * common.linetype_scale as f32;
    let (pattern_length, pattern) = resolve_pattern(&document.line_types, lt_name, lt_scale);

    let line_weight_px = {
        let ew = &common.line_weight;
        let viewport_lineweight = (viewport.is_some() && matches!(ew, LineWeight::ByLayer))
        .then(|| {
            viewport_override_for_layer(
                document,
                layer,
                viewport,
                document::objects::KnownXRecordKind::LayerViewportLineweightOverride,
            )
            .and_then(|value| value.as_i32())
            .map(|value| LineWeight::from_value(value as i16))
        })
        .flatten();
        let resolved = match ew {
            // Default is a width of its own, not the layer's.
            LineWeight::ByLayer | LineWeight::ByBlock => viewport_lineweight
                .as_ref()
                .or_else(|| layer.map(|l| &l.line_weight))
                .unwrap_or(&LineWeight::Default),
            _ => ew,
        };
        lineweight_to_px(resolved)
    };

    (entity_color, pattern_length, pattern, line_weight_px, aci)
}

pub fn render_style_for_viewport(
    document: &Document,
    e: &EntityType,
    viewport: Option<Handle>,
) -> ([f32; 4], f32, [f32; 8], f32, u8) {
    let mut style = render_style_for_common_viewport(document, e.common(), viewport);
    if has_no_lineweight(e) {
        style.3 = NO_LINEWEIGHT_PX;
    }
    style
}

/// The width of what has no lineweight: the thinnest line there is, one pixel
/// on the screen and a hairline on paper.
const NO_LINEWEIGHT_PX: f32 = 0.0;

/// A point marks a place. Its lineweight property is kept, but the marker is
/// thin whatever it says, as in other CAD programs.
pub(in crate::scene) fn has_no_lineweight(e: &EntityType) -> bool {
    matches!(e, EntityType::Point(_))
}

pub fn has_resolved_book_color_common(
    document: &Document,
    common: &document::entities::EntityCommon,
) -> bool {
    common
        .color_book_handle
        .filter(|handle| handle.is_valid())
        .and_then(|handle| document.objects.get(&handle))
        .is_some_and(|object| matches!(object, document::objects::ObjectType::BookColor(_)))
}

pub fn has_resolved_book_color(document: &Document, e: &EntityType) -> bool {
    has_resolved_book_color_common(document, e.common())
}

/// Resolved render style used as the inheritance source for a block child's
/// ByBlock properties (the INSERT's own style) or its layer-0 properties (the
/// INSERT's *layer* style). Bundled so it threads through the block-expansion
/// call chain as a single value.
#[derive(Clone, Copy, Debug)]
pub struct InheritStyle {
    pub color: [f32; 4],
    pub pat_len: f32,
    pub pat: [f32; 8],
    pub lw_px: f32,
    /// The layer is turned off. A block member on layer 0 shows on the
    /// layer of the reference that places it, so it is hidden with it; the
    /// members on other layers are not.
    pub off: bool,
}

/// An INSERT's dash pattern as its ByBlock children inherit it: the linetype is
/// the INSERT's, but the linetype scale that applies is the child's own.
pub fn insert_pattern_for_children(
    common: &document::entities::EntityCommon,
    pat_len: f32,
    pat: [f32; 8],
) -> (f32, [f32; 8]) {
    let own_scale = common.linetype_scale as f32;
    if !own_scale.is_finite() || own_scale.abs() <= 1.0e-9 {
        return (pat_len, pat);
    }
    (pat_len / own_scale, pat.map(|value| value / own_scale))
}

/// Convert a concrete (already layer-resolved) lineweight to display pixels.
/// Kept below 1 px for thin weights so plots and SVG get the true width;
/// the GPU paths draw at least 1 px (#1749).
pub fn lineweight_to_px(lw: &LineWeight) -> f32 {
    lw.millimeters()
        .map_or_else(
            crate::scene::cache::block_cache::default_lineweight_mm,
            |mm| mm as f32,
        )
        * MM_TO_PX
}

/// Resolve a layer's own color / linetype / lineweight to concrete render
/// values — what a fully-ByLayer entity on that layer would draw as. Used for
/// the layer-0 block rule: a block child on layer "0" inherits the block
/// reference's layer through this. Color is returned RAW (background adaptation
/// happens at emit time). Falls back to white / Continuous / the default
/// lineweight when the layer is missing.
pub fn layer_render_style(document: &Document, layer_name: &str) -> InheritStyle {
    layer_render_style_viewport(document, layer_name, None)
}

pub fn layer_render_style_viewport(
    document: &Document,
    layer_name: &str,
    viewport: Option<Handle>,
) -> InheritStyle {
    let layer = document.layers.get(layer_name);
    let has_vp = viewport.is_some();
    let viewport_color = if has_vp {
        viewport_override(
            document,
            layer_name,
            viewport,
            document::objects::KnownXRecordKind::LayerViewportColorOverride,
        )
        .and_then(|value| value.as_i32())
        .map(layer_override_color)
    } else {
        None
    };
    let color = viewport_color
        .as_ref()
        .or_else(|| layer.map(|layer| &layer.color))
        .unwrap_or(&AcadColor::WHITE);
    let [r, g, b, _] = tess_util::aci_to_rgba(color);
    let alpha = if has_vp {
        viewport_override(
            document,
            layer_name,
            viewport,
            document::objects::KnownXRecordKind::LayerViewportAlphaOverride,
        )
        .and_then(|value| value.as_i32())
        .map(|value| document::types::Transparency::from_alpha_value(value as u32))
        .or_else(|| layer.map(|layer| layer.transparency))
        .map(|transparency| 1.0 - transparency.as_percent() as f32)
        .unwrap_or(1.0)
    } else {
        layer
            .map(|layer| layer.transparency)
            .map(|transparency| 1.0 - transparency.as_percent() as f32)
            .unwrap_or(1.0)
    };
    let lt_name = if has_vp {
        viewport_override(
            document,
            layer_name,
            viewport,
            document::objects::KnownXRecordKind::LayerViewportLinetypeOverride,
        )
        .and_then(|value| value.as_handle())
        .and_then(|handle| {
            document
                .line_types
                .iter()
                .find(|line_type| line_type.handle == handle)
        })
        .map(|line_type| line_type.name.as_str())
        .or_else(|| layer.map(|layer| layer.line_type.as_str()))
        .unwrap_or("Continuous")
    } else {
        layer
            .map(|layer| layer.line_type.as_str())
            .unwrap_or("Continuous")
    };
    let lt_scale = document.header.linetype_scale as f32;
    let (pat_len, pat) = resolve_pattern(&document.line_types, lt_name, lt_scale);
    let viewport_lineweight = if has_vp {
        viewport_override(
            document,
            layer_name,
            viewport,
            document::objects::KnownXRecordKind::LayerViewportLineweightOverride,
        )
        .and_then(|value| value.as_i32())
        .map(|value| LineWeight::from_value(value as i16))
    } else {
        None
    };
    let lw = viewport_lineweight
        .as_ref()
        .or_else(|| layer.map(|layer| &layer.line_weight))
        .unwrap_or(&LineWeight::Default);
    InheritStyle {
        color: [r, g, b, alpha],
        pat_len,
        pat,
        lw_px: lineweight_to_px(lw),
        off: layer.is_some_and(|layer| layer.flags.off),
    }
}

pub use crate::entities::block_ref::is_effective_layer_zero;

/// Like `render_style_for` but resolves a block sub-entity's inherited
/// properties: ByBlock inherits the INSERT's style, and (the layer-0 rule) a
/// sub-entity on layer "0" with ByLayer properties inherits the INSERT's
/// *layer* style (`l0`). Explicit properties always win. Call this for
/// exploded block sub-entities so color/linetype/lineweight propagate right.
pub fn render_style_for_block_sub(
    document: &Document,
    e: &EntityType,
    insert_color: [f32; 4],
    insert_pat_len: f32,
    insert_pat: [f32; 8],
    insert_lw_px: f32,
    l0: InheritStyle,
) -> ([f32; 4], f32, [f32; 8], f32, u8) {
    render_style_for_block_sub_viewport(
        document,
        e,
        (insert_color, insert_pat_len, insert_pat, insert_lw_px),
        l0,
        None,
    )
}

/// `insert` is the style of the reference: its colour, its dash pattern with
/// the length, and its line weight in pixels.
pub fn render_style_for_block_sub_viewport(
    document: &Document,
    e: &EntityType,
    insert: ([f32; 4], f32, [f32; 8], f32),
    l0: InheritStyle,
    viewport: Option<Handle>,
) -> ([f32; 4], f32, [f32; 8], f32, u8) {
    let (insert_color, insert_pat_len, insert_pat, insert_lw_px) = insert;
    let (color, pat_len, pat, lw_px, aci) = render_style_for_viewport(document, e, viewport);
    let common = e.common();
    let on_l0 = is_effective_layer_zero(&common.layer);

    let has_book_color = has_resolved_book_color(document, e);
    let resolved_rgb = if !has_book_color && common.color == AcadColor::ByBlock {
        insert_color
    } else if !has_book_color && on_l0 && common.color == AcadColor::ByLayer {
        l0.color
    } else {
        color
    };
    let alpha = if common.transparency.is_by_block() {
        insert_color[3]
    } else if on_l0 && common.transparency.is_by_layer() {
        l0.color[3]
    } else {
        color[3]
    };
    let final_color = [resolved_rgb[0], resolved_rgb[1], resolved_rgb[2], alpha];

    let lt_bylayer = common.linetype.is_empty() || common.linetype.eq_ignore_ascii_case("bylayer");
    let (final_pat_len, final_pat) = if common.linetype.eq_ignore_ascii_case("byblock") {
        (insert_pat_len, insert_pat)
    } else if on_l0 && lt_bylayer {
        (l0.pat_len, l0.pat)
    } else {
        (pat_len, pat)
    };

    let final_lw = if has_no_lineweight(e) {
        NO_LINEWEIGHT_PX
    } else if matches!(common.line_weight, LineWeight::ByBlock) {
        insert_lw_px
    } else if on_l0 && matches!(common.line_weight, LineWeight::ByLayer) {
        l0.lw_px
    } else {
        lw_px
    };

    (final_color, final_pat_len, final_pat, final_lw, aci)
}

/// How far `color`, drawn for colour index `aci`, was faded toward
/// `background` (a locked layer, a reference, REFEDIT): the share of the way
/// from the index's screen colour, the same on every channel the way moves.
/// `None` for the index's own colour, or for a colour off that way.
pub(super) fn index_fade_share(color: [f32; 4], aci: u8, background: [f32; 4]) -> Option<f32> {
    let [r, g, b] = crate::display::screen_palette::screen_rgb(aci);
    let own = [r, g, b, color[3]];
    [own, adapt_to_bg(own, background)].into_iter().find_map(|base| {
        let mut share: Option<f32> = None;
        for channel in 0..3 {
            let way = background[channel] - base[channel];
            let moved = color[channel] - base[channel];
            if way.abs() < 0.05 {
                if moved.abs() > 0.01 {
                    return None;
                }
                continue;
            }
            let along = moved / way;
            match share {
                Some(known) if (known - along).abs() > 0.01 => return None,
                Some(_) => {}
                None => share = Some(along),
            }
        }
        share.filter(|share| *share > 0.01 && *share < 0.99)
    })
}

/// Adapt white→black or black→white based on background luminance.
/// White entities on light backgrounds become black, black entities on dark
/// backgrounds become white. An index's marked screen colour takes its colour
/// for the background (`screen_palette`): a light sheet darkens the greys.
/// All other colors pass through unchanged.
pub fn adapt_to_bg(color: [f32; 4], bg: [f32; 4]) -> [f32; 4] {
    let lum = 0.299 * bg[0] + 0.587 * bg[1] + 0.114 * bg[2];
    // Only exact white / black swap: that is colour 7 (and interface colours).
    // Authored colours reach here nudged off both, so they stay as drawn —
    // a true-colour white mask on a light sheet remains white. (#1500)
    let is_white = color[..3] == [1.0; 3];
    let is_black = color[..3] == [0.0; 3];
    if is_white && lum > 0.5 {
        [0.0, 0.0, 0.0, color[3]]
    } else if is_black && lum <= 0.5 {
        [1.0, 1.0, 1.0, color[3]]
    } else if let Some([r, g, b]) =
        crate::display::screen_palette::for_background([color[0], color[1], color[2]], lum > 0.5)
            .or_else(|| crate::display::screen_palette::index_250_for([color[0], color[1], color[2]], lum))
    {
        [r, g, b, color[3]]
    } else {
        color
    }
}

/// What the shaders' `resolve_bg` does, on the CPU: for wires taken from a
/// set that may have been built under another background (sets are shared
/// across backgrounds, `Scene::sets_follow_background`) and leave the GPU,
/// a plot among them.
pub fn resolve_rules_for_bg(wires: &mut [WireModel], bg: [f32; 4]) {
    for wire in wires {
        let (_, rule) = crate::scene::pipeline::wire_gpu::bg_rule_of(wire, wire.color);
        if rule == 2.0 {
            wire.color = bg;
        } else if crate::scene::pipeline::wire_gpu::rule_adapts(rule) {
            let raw = wire.bg_adapt.as_deref().map_or(wire.color, |adapt| adapt.raw_color);
            wire.color = adapt_to_bg(raw, bg);
        }
        if wire.text_verts.is_empty() {
            continue;
        }
        let rules: Vec<([f32; 4], f32)> = wire
            .text_verts
            .iter()
            .enumerate()
            .map(|(index, vertex)| crate::scene::pipeline::wire_gpu::text_bg_rule_of(wire, index, vertex.color))
            .collect();
        if rules.iter().all(|(_, rule)| *rule == 0.0) {
            continue;
        }
        let geom = std::sync::Arc::make_mut(&mut wire.geom);
        for (vertex, (raw, rule)) in geom.text_verts.iter_mut().zip(rules) {
            if crate::scene::pipeline::wire_gpu::rule_adapts(rule) {
                vertex.color = adapt_to_bg(raw, bg);
            }
        }
    }
}

/// Re-resolve display colours for `bg`, for wires that recorded what their
/// resolution consumed.
///
/// This is what lets a set tessellated under one background be shown under
/// another without rebuilding it: the geometry never depended on the
/// background, only the colours did — see the `let _ = bg_color;` in
/// `block_cache::local_wires_for`.
///
/// Every colour is recomputed from `raw_color`, never from the current
/// `color`, so the pass is idempotent and safe over a set that mixes memoized
/// wires with freshly tessellated ones. Recomputing from `color` would not be:
/// `adapt_to_bg` maps a near-white colour to pure black, and pure black back
/// to pure *white*, so a second application loses the original tint.
///
/// Wires with `bg_adapt: None` — everything not built by `Batches::finalize` —
/// are left alone.
pub fn resolve_colors_for_bg(wires: &mut [WireModel], bg: [f32; 4]) {
    for wire in wires {
        let Some(adapt) = wire.bg_adapt.as_deref() else {
            continue;
        };
        let contrast = adapt.contrast_bg.unwrap_or(bg);
        wire.color = if adapt.canvas_color {
            bg
        } else if adapt.preserve_color {
            adapt.raw_color
        } else {
            adapt_to_bg(adapt.raw_color, contrast)
        };
        if !adapt.preserve_color && !wire.text_verts.is_empty() {
            let geom = std::sync::Arc::make_mut(&mut wire.geom);
            for (vertex, raw) in geom.text_verts.iter_mut().zip(&adapt.text_raw_colors) {
                vertex.color = adapt_to_bg(*raw, contrast);
            }
        }
    }
}
