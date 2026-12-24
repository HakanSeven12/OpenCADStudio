use document::entities::attribute_definition::{
    HorizontalAlignment as AHA, MTextFlag, VerticalAlignment as AVA,
};
use document::entities::{AttributeDefinition, AttributeEntity};
use document::types::Vector3;

use crate::entities::common::{
    edit_angle_prop as edit_angle, edit_factor_prop as edit_factor, edit_prop as edit, parse_prop,
    ro_prop as ro, square_grip, PropKind,
};
use crate::entities::text_support::{
    layout_mtext_as_stored, resolve_dxf_special_chars, resolve_text_style, text_local_bounds,
    MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
};
use crate::entities::traits::{Grippable, PropertyEditable, RenderConvertible, Transformable};
use crate::entities::transform::EntityTransform;
use crate::display::render_entity::{GlyphRun, RenderEntity, RenderObject, TextStroke};
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};
use crate::display::wire_model::SnapHint;
use crate::text::lff;
use crate::entities::transform;
use crate::t;

// ── Shared helpers ────────────────────────────────────────────────────────────

/// Bundle of the fields both attribute kinds carry. Lets the render builder
/// stay generic over ATTDEF vs ATTRIB.
struct AttrTextInputs<'a> {
    value: &'a str,
    insertion_point: Vector3,
    alignment_point: Vector3,
    height: f64,
    rotation: f64,
    width_factor: f64,
    oblique_angle: f64,
    text_style: &'a str,
    /// The layer whose colour a `\C256;` (ByLayer) run takes.
    layer: &'a str,
    text_generation_flags: i16,
    horizontal_alignment: AHA,
    vertical_alignment: AVA,
    normal: Vector3,
    mtext_flag: MTextFlag,
    is_multiline: bool,
    line_count: i16,
    rectangle_width: f64,
    /// The width and height the embedded MTEXT was laid out at.
    extents: [f64; 2],
    /// A multi-line attribute's embedded MTEXT: its insertion point and
    /// attachment point, which place the text.
    embedded: Option<(Vector3, document::entities::mtext::AttachmentPoint)>,
}

fn halign_str(a: AHA) -> &'static str {
    match a {
        AHA::Left => "Left",
        AHA::Center => "Center",
        AHA::Right => "Right",
        AHA::Aligned => "Aligned",
        AHA::Middle => "Middle",
        AHA::Fit => "Fit",
    }
}

fn valign_str(a: AVA) -> &'static str {
    match a {
        AVA::Baseline => "Baseline",
        AVA::Bottom => "Bottom",
        AVA::Middle => "Middle",
        AVA::Top => "Top",
    }
}

fn parse_halign(s: &str) -> Option<AHA> {
    Some(match s {
        "Left" => AHA::Left,
        "Center" => AHA::Center,
        "Right" => AHA::Right,
        "Aligned" => AHA::Aligned,
        "Middle" => AHA::Middle,
        "Fit" => AHA::Fit,
        _ => return None,
    })
}

fn parse_valign(s: &str) -> Option<AVA> {
    Some(match s {
        "Baseline" => AVA::Baseline,
        "Bottom" => AVA::Bottom,
        "Middle" => AVA::Middle,
        "Top" => AVA::Top,
        _ => return None,
    })
}

fn bool_yn(b: bool) -> &'static str {
    if b {
        "Yes"
    } else {
        "No"
    }
}

fn mtext_flag_str(f: MTextFlag) -> &'static str {
    match f {
        MTextFlag::SingleLine => "SingleLine",
        MTextFlag::MultiLine => "MultiLine",
        MTextFlag::ConstantMultiLine => "ConstantMultiLine",
    }
}

/// Render text strokes for an attribute, honouring alignment, oblique angle,
/// width factor, generation flags (backward / upside-down), text-style
/// resolution, and basic multiline splitting on `\n` / `\\P`.
/// Laid-out character cells of a multi-line (MTEXT) attribute: the layout's
/// glyph boxes, the point they are relative to and the layout rotation.
pub type AttrCells = (Vec<crate::entities::text_support::GlyphBox>, [f64; 2], f32);

fn build_attr_render(input: AttrTextInputs<'_>, document: &document::Document) -> RenderEntity {
    build_attr_layout(input, document, None)
}

/// [`build_attr_render`], also handing back a multi-line attribute's
/// character cells in `cells` (left `None` for a single-line one).
fn build_attr_layout(
    mut input: AttrTextInputs<'_>,
    document: &document::Document,
    cells: Option<&mut Option<AttrCells>>,
) -> RenderEntity {
    let normal = (input.normal.x, input.normal.y, input.normal.z);
    let (wsx, wsy, wsz) = transform::ocs_point_to_wcs(
        (
            input.insertion_point.x,
            input.insertion_point.y,
            input.insertion_point.z,
        ),
        normal,
    );
    let snap_pt = glam::DVec3::new(wsx, wsy, wsz);

    let resolved = resolve_text_style(input.text_style, document);

    // The entity stores the FINAL width factor / oblique angle (same rule
    // as TEXT). Use it as-is; fall back to the style only when the parser
    // reports a default-omitted 0.0.
    let base_wf = if input.width_factor.abs() > 1e-9 {
        (input.width_factor as f32).clamp(0.01, 100.0)
    } else {
        resolved.width_factor.max(0.01)
    };
    // text_generation_flags bit 2 (backward) flips width-factor sign; the
    // TextStyle's own is_backward is XOR-combined so mirror-twice cancels.
    let attr_backward = (input.text_generation_flags & 2) != 0;
    let mut width_factor = base_wf;
    // Upside-down (bit 4 / TextStyle.is_upside_down) mirrors the text over its
    // baseline: half a turn of backward text — same as Text.
    let attr_upside_down = (input.text_generation_flags & 4) != 0;
    let upside_down = attr_upside_down ^ resolved.is_upside_down;
    if attr_backward ^ resolved.is_backward ^ upside_down {
        width_factor = -width_factor;
    }

    let rotation = if upside_down {
        input.rotation as f32 + std::f32::consts::PI
    } else {
        input.rotation as f32
    };
    // An oblique angle of 0 is the attribute's own, as on TEXT.
    let oblique_angle = input.oblique_angle as f32;

    // Align / Fit run the text along the baseline between the two points:
    // Fit stretches its width, Align scales its height too.
    let (mut rotation, mut width_factor) = (rotation, width_factor);
    let span = (
        input.alignment_point.x - input.insertion_point.x,
        input.alignment_point.y - input.insertion_point.y,
    );
    let length = span.0.hypot(span.1);
    if matches!(input.horizontal_alignment, AHA::Aligned | AHA::Fit)
        && length > 1.0e-9
        && !input.value.contains("\\P")
    {
        if let Some(b) = text_local_bounds(
            &resolved.font_name,
            &resolve_dxf_special_chars(input.value),
            input.height as f32,
            width_factor.abs(),
            oblique_angle,
        )
        .filter(|b| b.advance > 1.0e-6)
        {
            let scale = length / b.advance as f64;
            rotation = span.1.atan2(span.0) as f32;
            if upside_down {
                rotation += std::f32::consts::PI;
            }
            if matches!(input.horizontal_alignment, AHA::Aligned) {
                input.height *= scale;
            } else {
                width_factor *= scale as f32;
            }
        }
    }

    // Anchor selection mirrors Text: only Left/Baseline uses insertion_point;
    // every other alignment uses alignment_point.
    let needs_align_pt = !(matches!(input.horizontal_alignment, AHA::Left)
        && matches!(input.vertical_alignment, AVA::Baseline));
    let anchor_f64 = if needs_align_pt {
        [input.alignment_point.x, input.alignment_point.y]
    } else {
        [input.insertion_point.x, input.insertion_point.y]
    };

    // MText-flag attributes (`mtext_flag = MultiLine | ConstantMultiLine`)
    // route through the shared MText pipeline so every inline format code
    // (`\f`, `\C`/`\c`, `\H`, `\W`, `\Q`, `\T`, `\A`, `\p…`, decorations,
    // stacked fractions, …) reaches the stroke output. SingleLine attribs
    // keep the Text-style anchor math below — they don't accept MText codes
    // in the DXF spec.
    if matches!(
        input.mtext_flag,
        MTextFlag::MultiLine | MTextFlag::ConstantMultiLine
    ) {
        let display_value = if input.value.is_empty() {
            String::new()
        } else {
            input.value.to_string()
        };
        // The embedded MTEXT places the text, at its insertion point by its
        // attachment point; the attribute's own justification and points
        // only stand in when there is none.
        let (attach_h_anchor, v_anchor, anchor_pt) = match input.embedded {
            Some((point, attachment)) => {
                use document::entities::mtext::AttachmentPoint as AP;
                let h = match attachment {
                    AP::TopCenter | AP::MiddleCenter | AP::BottomCenter => 0.5,
                    AP::TopRight | AP::MiddleRight | AP::BottomRight => 1.0,
                    _ => 0.0,
                };
                let v = match attachment {
                    AP::TopLeft | AP::TopCenter | AP::TopRight => MTextVAnchor::Top,
                    AP::MiddleLeft | AP::MiddleCenter | AP::MiddleRight => MTextVAnchor::Middle,
                    _ => MTextVAnchor::Bottom,
                };
                // The embedded MTEXT's point is WCS; the layout is in the
                // attribute's OCS.
                let (x, y, z) = transform::wcs_point_to_ocs((point.x, point.y, point.z), normal);
                (h, v, Vector3::new(x, y, z))
            }
            None => {
                let h: f32 = match input.horizontal_alignment {
                    AHA::Left => 0.0,
                    AHA::Center | AHA::Middle => 0.5,
                    AHA::Right | AHA::Aligned | AHA::Fit => 1.0,
                };
                let v = match input.vertical_alignment {
                    AVA::Top => MTextVAnchor::Top,
                    AVA::Middle => MTextVAnchor::Middle,
                    AVA::Baseline | AVA::Bottom => MTextVAnchor::Bottom,
                };
                let needs_align_pt = !(matches!(input.horizontal_alignment, AHA::Left)
                    && matches!(input.vertical_alignment, AVA::Baseline));
                let point = if needs_align_pt {
                    input.alignment_point
                } else {
                    input.insertion_point
                };
                (h, v, point)
            }
        };
        // Compose a ResolvedTextStyle that carries the merged width-factor
        // sign (entity backward XOR style backward) and the
        // entity-overridden oblique. is_upside_down is false because the
        // backwards / upside-down flips are already folded into `rotation`
        // and `width_factor`.
        let style_for_mtext = ResolvedTextStyle {
            font_name: resolved.font_name.clone(),
            width_factor: width_factor.abs(),
            oblique_angle,
            is_backward: width_factor < 0.0,
            is_upside_down: false,
            is_vertical: false,
        };
        let layout = layout_mtext_as_stored(
            &MTextRenderOpts {
                layer_color: crate::entities::text_support::layer_inline_color(input.layer, document),
                // Not an MTEXT: text in a fixed box, never columnar.
                columns: Default::default(),
                value: &display_value,
                insertion: [anchor_pt.x, anchor_pt.y, anchor_pt.z],
                height: input.height as f32,
                rect_w: input.rectangle_width as f32,
                rotation,
                style: &style_for_mtext,
                attach_h_anchor,
                v_anchor,
                line_spacing_factor: 1.0,
                exact_line_spacing: false,
                rectangle_height: 0.0,
                vertical_text: false,
                want_glyph_boxes: cells.is_some(),
                break_long_words: false,
            },
            &input.extents,
        );
        if let Some(out) = cells {
            *out = Some((
                layout.glyph_boxes.clone(),
                [anchor_pt.x, anchor_pt.y],
                rotation,
            ));
        }
        let _ = input.line_count;
        let _ = input.is_multiline;
        return RenderEntity {
            pick_tris: Vec::new(),
            object: RenderObject::Text(layout.strokes),
            snap_pts: vec![(snap_pt, SnapHint::Insertion)],
            tangent_geoms: vec![],
            key_vertices: vec![],
            fill_tris: vec![],
        };
    }

    // SingleLine path — anchor maths uses glyph bounds for accurate
    // horizontal / vertical positioning against alignment_point.
    let raw_value = input.value.to_string();
    let plain: Vec<String> = raw_value
        .replace("\\P", "\n")
        .split('\n')
        .map(|l| l.to_string())
        .collect();
    // An empty attribute value renders nothing — matching AutoCAD, where a
    // filled-in INSERT attribute left blank shows no text. The old `[value]`
    // fallback only ever fired when the value was already empty (and never
    // carried the tag), so it drew stray "[]" brackets for every blank
    // attribute. An ATTDEF preview passes its tag as the value (non-empty), so
    // it never reached this branch and is unaffected.
    let lines: Vec<String> = if plain.iter().all(|l| l.is_empty()) {
        Vec::new()
    } else {
        plain
    };

    let line_height = (input.height as f32) * 1.4; // typical CXF inter-line gap
    let (cos_r, sin_r) = (rotation.cos() as f64, rotation.sin() as f64);

    let mut strokes_all = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        // For width calculations strip MText decorations / DXF specials.
        let value_for_bounds = resolve_dxf_special_chars(line);
        let bounds = text_local_bounds(
            &resolved.font_name,
            &value_for_bounds,
            input.height as f32,
            width_factor,
            oblique_angle,
        );
        let (anchor_local_x, anchor_local_y) = if let Some(b) = bounds {
            // Horizontal anchor uses the pen advance box so leading /
            // trailing spaces keep their width. Backward text grows in −x.
            let ax = match input.horizontal_alignment {
                AHA::Left => 0.0,
                AHA::Center | AHA::Middle => b.advance * 0.5 * width_factor.signum(),
                AHA::Right => b.advance * width_factor.signum(),
                // Back from the second point, along the line to the first.
                AHA::Aligned | AHA::Fit if upside_down => -b.advance,
                AHA::Aligned | AHA::Fit => b.advance,
            };
            // As TEXT: the font's height and descender decide, Middle
            // (72 = 4) centres on the strokes.
            let ay = match input.vertical_alignment {
                _ if matches!(input.horizontal_alignment, AHA::Middle) => {
                    (b.ink_min[1] + b.ink_max[1]) * 0.5
                }
                AVA::Baseline => 0.0,
                AVA::Bottom => {
                    -(input.height as f32)
                        * crate::entities::text_support::descent_ratio(&resolved.font_name)
                }
                AVA::Middle => input.height as f32 * 0.5,
                AVA::Top => input.height as f32,
            };
            (ax, ay)
        } else {
            (0.0, 0.0)
        };
        let line_offset_y = -(i as f32) * line_height;
        let local_y_for_line = anchor_local_y - line_offset_y;
        let origin: [f64; 2] = [
            anchor_f64[0] - (anchor_local_x as f64 * cos_r - local_y_for_line as f64 * sin_r),
            anchor_f64[1] - (anchor_local_x as f64 * sin_r + local_y_for_line as f64 * cos_r),
        ];
        // Parse `%%` codes through document (same as TEXT), re-encoded for the
        // stroke tessellator, so attribute text shares the one parser.
        let encoded = crate::entities::text::acad_text_encode(line);
        let (strokes, fill_tris) = lff::tessellate_text_ex(
            [0.0, 0.0],
            input.height as f32,
            rotation,
            width_factor,
            oblique_angle,
            &resolved.font_name,
            &encoded,
        );
        strokes_all.push(TextStroke {
            strokes,
            origin,
            color: None,
            by_layer: false,
            fill_tris,
            // An attribute out of the XY plane (a block aimed in 3D) lies in
            // its own object coordinate plane.
            plane: crate::display::render_entity::ocs_text_plane(
                input.normal,
                origin,
                input.insertion_point.z,
            ),
            // Carry a GlyphRun so the attribute renders as SDF glyph quads
            // (same as TEXT); the strokes above are the historical fallback and
            // are suppressed by the per-group SDF path.
            run: Some(GlyphRun {
                text: encoded,
                font: resolved.font_name.clone(),
                height: input.height as f32,
                rotation,
                width_factor,
                oblique: oblique_angle,
                tracking: 1.0,
                bold: false,
                aci: None,
            }),
        });
    }
    let _ = input.line_count; // round-trip only — recomputed above

    RenderEntity {
        pick_tris: Vec::new(),
        object: RenderObject::Text(strokes_all),
        snap_pts: vec![(snap_pt, SnapHint::Insertion)],
        tangent_geoms: vec![],
        key_vertices: vec![],
        fill_tris: vec![],
    }
}

// ── AttributeDefinition ───────────────────────────────────────────────────────

impl RenderConvertible for AttributeDefinition {
    fn to_render(&self, document: &document::Document) -> Option<RenderEntity> {
        // A definition shows its tag; the value appears only on the block
        // references (block content renders a constant one's value itself).
        Some(build_attr_render(
            AttrTextInputs {
                value: &self.tag,
                insertion_point: self.insertion_point,
                alignment_point: self.alignment_point,
                height: self.height,
                rotation: self.rotation,
                width_factor: self.width_factor,
                oblique_angle: self.oblique_angle,
                text_style: &self.text_style,
                layer: &self.common.layer,
                text_generation_flags: self.text_generation_flags,
                horizontal_alignment: self.horizontal_alignment,
                vertical_alignment: self.vertical_alignment,
                normal: self.normal,
                // The tag is one line even on a multi-line definition.
                mtext_flag: MTextFlag::SingleLine,
                is_multiline: false,
                line_count: 1,
                rectangle_width: 0.0,
                extents: [0.0; 2],
                embedded: None,
            },
            document,
        ))
    }
}

fn is_plain_left(a: &AttributeDefinition) -> bool {
    a.is_multiline
        || matches!(
            (a.horizontal_alignment, a.vertical_alignment),
            (AHA::Left, AVA::Baseline)
        )
}

fn is_two_point(a: &AttributeDefinition) -> bool {
    !a.is_multiline && matches!(a.horizontal_alignment, AHA::Aligned | AHA::Fit)
}

fn dv(p: Vector3) -> glam::DVec3 {
    glam::DVec3::new(p.x, p.y, p.z)
}

fn shift(p: &mut Vector3, d: glam::DVec3) {
    p.x += d.x;
    p.y += d.y;
    p.z += d.z;
}

impl Grippable for AttributeDefinition {
    /// Left text has one grip at its start; every other justification adds
    /// the alignment point. Lock position only pins attributes on block
    /// references, never the definition itself.
    fn grips(&self) -> Vec<GripDef> {
        let mut grips = vec![square_grip(0, dv(self.insertion_point))];
        if !is_plain_left(self) {
            grips.push(square_grip(1, dv(self.alignment_point)));
        }
        grips
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        let current = if grip_id == 1 {
            self.alignment_point
        } else {
            self.insertion_point
        };
        let d = match apply {
            GripApply::Translate(d) => glam::DVec3::new(d.x, d.y, d.z),
            GripApply::Absolute(p) => glam::DVec3::new(p.x, p.y, p.z) - dv(current),
        };
        // A two-point definition stretches the moved endpoint; any other
        // grip moves the whole text.
        if is_two_point(self) {
            if grip_id == 1 {
                shift(&mut self.alignment_point, d);
            } else {
                shift(&mut self.insertion_point, d);
            }
            return;
        }
        shift(&mut self.insertion_point, d);
        shift(&mut self.alignment_point, d);
        if let Some(m) = self.embedded_mtext.as_mut() {
            shift(&mut m.insertion_point, d);
        }
    }
}

const JUSTIFY_OPTIONS: [&str; 15] = [
    "Left",
    "Align",
    "Fit",
    "Center",
    "Middle",
    "Right",
    "Top left",
    "Top center",
    "Top right",
    "Middle left",
    "Middle center",
    "Middle right",
    "Bottom left",
    "Bottom center",
    "Bottom right",
];

fn justify_label(a: &AttributeDefinition) -> &'static str {
    match (a.horizontal_alignment, a.vertical_alignment) {
        (AHA::Aligned, _) => "Align",
        (AHA::Fit, _) => "Fit",
        (AHA::Middle, _) => "Middle",
        (AHA::Left, AVA::Baseline) => "Left",
        (AHA::Center, AVA::Baseline) => "Center",
        (AHA::Right, AVA::Baseline) => "Right",
        (AHA::Left, AVA::Top) => "Top left",
        (AHA::Center, AVA::Top) => "Top center",
        (AHA::Right, AVA::Top) => "Top right",
        (AHA::Left, AVA::Middle) => "Middle left",
        (AHA::Center, AVA::Middle) => "Middle center",
        (AHA::Right, AVA::Middle) => "Middle right",
        (AHA::Left, AVA::Bottom) => "Bottom left",
        (AHA::Center, AVA::Bottom) => "Bottom center",
        (AHA::Right, AVA::Bottom) => "Bottom right",
    }
}

fn parse_justify(s: &str) -> Option<(AHA, AVA)> {
    Some(match s {
        "Left" => (AHA::Left, AVA::Baseline),
        "Align" | "Aligned" => (AHA::Aligned, AVA::Baseline),
        "Fit" => (AHA::Fit, AVA::Baseline),
        "Center" => (AHA::Center, AVA::Baseline),
        "Middle" => (AHA::Middle, AVA::Baseline),
        "Right" => (AHA::Right, AVA::Baseline),
        "Top left" => (AHA::Left, AVA::Top),
        "Top center" => (AHA::Center, AVA::Top),
        "Top right" => (AHA::Right, AVA::Top),
        "Middle left" => (AHA::Left, AVA::Middle),
        "Middle center" => (AHA::Center, AVA::Middle),
        "Middle right" => (AHA::Right, AVA::Middle),
        "Bottom left" => (AHA::Left, AVA::Bottom),
        "Bottom center" => (AHA::Center, AVA::Bottom),
        "Bottom right" => (AHA::Right, AVA::Bottom),
        _ => return None,
    })
}

/// The text and frame of a single-line attribute, a definition (its tag)
/// or a value, as its justification is worked out from.
struct AttrRun<'a> {
    text: &'a str,
    text_style: &'a str,
    height: f64,
    width_factor: f64,
    oblique_angle: f64,
    rotation: f64,
    horizontal_alignment: AHA,
    vertical_alignment: AVA,
}

/// Offset of the justification anchor from the baseline start, in the
/// text's own frame (the shown text measured with its style's font).
fn justify_offset(a: &AttrRun<'_>) -> Option<(f64, f64)> {
    justify_offset_in(a, &crate::entities::common::style_font(a.text_style))
}

/// [`justify_offset`] measured with `font`, the font the attribute's style
/// resolves to.
fn justify_offset_in(a: &AttrRun<'_>, font: &str) -> Option<(f64, f64)> {
    let b = text_local_bounds(
        font,
        a.text,
        a.height as f32,
        a.width_factor as f32,
        a.oblique_angle as f32,
    )?;
    let ax = match a.horizontal_alignment {
        AHA::Left => 0.0,
        AHA::Center | AHA::Middle => b.advance as f64 * 0.5,
        AHA::Right | AHA::Aligned | AHA::Fit => b.advance as f64,
    };
    let ay = match a.vertical_alignment {
        _ if matches!(a.horizontal_alignment, AHA::Middle) => {
            (b.ink_min[1] + b.ink_max[1]) as f64 * 0.5
        }
        AVA::Baseline => 0.0,
        AVA::Bottom => -a.height * crate::entities::text_support::descent_ratio(font) as f64,
        AVA::Middle => a.height * 0.5,
        AVA::Top => a.height,
    };
    Some((ax, ay))
}

/// The baseline start a justified attribute stores as its insertion point:
/// the alignment point minus the justification offset.
fn text_start(a: &AttrRun<'_>, alignment_point: Vector3) -> Vector3 {
    start_from_offset(a, alignment_point, justify_offset(a))
}

fn start_from_offset(
    a: &AttrRun<'_>,
    alignment_point: Vector3,
    offset: Option<(f64, f64)>,
) -> Vector3 {
    let Some((x, y)) = offset else {
        return alignment_point;
    };
    let (sin, cos) = a.rotation.sin_cos();
    let (dx, dy) = (x * cos - y * sin, x * sin + y * cos);
    let p = alignment_point;
    Vector3::new(p.x - dx, p.y - dy, p.z)
}

/// The baseline start a justified definition stores as its insertion point
/// (the alignment point minus the justification offset).
pub fn definition_text_start(a: &AttributeDefinition) -> Vector3 {
    text_start(&definition_run(a), a.alignment_point)
}

fn definition_run(a: &AttributeDefinition) -> AttrRun<'_> {
    AttrRun {
        text: &a.tag,
        text_style: &a.text_style,
        height: a.height,
        width_factor: a.width_factor,
        oblique_angle: a.oblique_angle,
        rotation: a.rotation,
        horizontal_alignment: a.horizontal_alignment,
        vertical_alignment: a.vertical_alignment,
    }
}

fn rotate(a: &AttributeDefinition, (x, y): (f64, f64)) -> (f64, f64) {
    let (sin, cos) = a.rotation.sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

/// [`definition_text_start`] for an attribute, measured on its value.
pub fn attribute_text_start(a: &AttributeEntity) -> Vector3 {
    text_start(&attribute_run(a), a.alignment_point)
}

fn attribute_run(a: &AttributeEntity) -> AttrRun<'_> {
    AttrRun {
        text: &a.value,
        text_style: &a.text_style,
        height: a.height,
        width_factor: a.width_factor,
        oblique_angle: a.oblique_angle,
        rotation: a.rotation,
        horizontal_alignment: a.horizontal_alignment,
        vertical_alignment: a.vertical_alignment,
    }
}

/// [`definition_text_start`] measured with `font`, the font the definition's
/// style resolves to in its drawing. For callers away from the thread whose
/// style fonts were seeded from that drawing, such as a save worker.
pub fn definition_text_start_in_font(a: &AttributeDefinition, font: &str) -> Vector3 {
    let run = definition_run(a);
    start_from_offset(&run, a.alignment_point, justify_offset_in(&run, font))
}

/// [`attribute_text_start`] measured with `font`, as
/// [`definition_text_start_in_font`].
pub fn attribute_text_start_in_font(a: &AttributeEntity, font: &str) -> Vector3 {
    let run = attribute_run(a);
    start_from_offset(&run, a.alignment_point, justify_offset_in(&run, font))
}

/// Whether a single-line attribute's insertion point is derived from its
/// alignment point: justified, but not Left-baseline (no alignment point)
/// and not Align/Fit (both points are given).
pub fn insertion_is_derived(h: AHA, v: AVA, multiline: bool) -> bool {
    !multiline
        && !matches!(h, AHA::Aligned | AHA::Fit)
        && !(matches!(h, AHA::Left) && matches!(v, AVA::Baseline))
}

fn yes_no(flag: bool) -> PropValue {
    PropValue::Choice {
        selected: if flag { t!("Yes") } else { t!("No") }.into_owned(),
        options: vec![t!("Yes").into_owned(), t!("No").into_owned()],
    }
}

fn is_yes(value: &str) -> bool {
    value == t!("Yes").as_ref() || value.eq_ignore_ascii_case("yes")
}

fn row(label: &str, field: &'static str, value: PropValue) -> Property {
    Property {
        label: label.into(),
        field,
        value,
    }
}

fn set_bit(flags: i16, bit: i16, on: bool) -> i16 {
    if on {
        flags | bit
    } else {
        flags & !bit
    }
}

/// What the Properties palette refuses for a definition, with the message
/// the reference shows.
pub fn validate_definition_property(field: &str, value: &str) -> Result<(), &'static str> {
    match field {
        "att_tag" if value.trim().is_empty() || value.trim().contains(char::is_whitespace) => {
            Err("Invalid argument Tag in setting TagString")
        }
        "att_h" | "att_wf"
            if !parse_prop(
                value,
                if field == "att_h" {
                    PropKind::Length
                } else {
                    PropKind::Factor
                },
            )
            .is_some_and(|v| v > 0.0) =>
        {
            Err("Invalid input")
        }
        _ => Ok(()),
    }
}

/// Multiple lines on: the value moves into an embedded MText anchored at the
/// start point. Off: back to single-line Left text.
fn set_multiline(a: &mut AttributeDefinition, on: bool) {
    if on == a.is_multiline {
        return;
    }
    a.is_multiline = on;
    if on {
        a.mtext_flag = MTextFlag::ConstantMultiLine;
        a.horizontal_alignment = AHA::Left;
        a.vertical_alignment = AVA::Top;
        a.alignment_point = a.insertion_point;
        a.line_count = a.default_value.split("\\P").count().max(1) as i16;
        let mut mtext = document::entities::MText::new();
        mtext.value = a.default_value.clone();
        mtext.insertion_point = a.insertion_point;
        mtext.height = a.height;
        mtext.rotation = a.rotation;
        mtext.style = a.text_style.clone();
        a.embedded_mtext = Some(Box::new(mtext));
    } else {
        a.mtext_flag = MTextFlag::SingleLine;
        a.horizontal_alignment = AHA::Left;
        a.vertical_alignment = AVA::Baseline;
        a.line_count = 1;
        a.default_value = a.default_value.replace("\\P", " ");
        a.embedded_mtext = None;
    }
}

impl PropertyEditable for AttributeDefinition {
    fn geometry_properties(&self, text_style_names: &[String]) -> Vec<PropSection> {
        let left = is_plain_left(self);
        // Text alignment is the anchor of every justification but Left.
        let alignment = |label: std::borrow::Cow<'static, str>, field: &'static str, v: f64| {
            if left {
                ro(label.as_ref(), field, String::new())
            } else {
                edit(label.as_ref(), field, v)
            }
        };
        let text_props = vec![
            row(
                t!("Tag").as_ref(),
                "att_tag",
                PropValue::PlainText(self.tag.clone()),
            ),
            row(
                t!("Annotative").as_ref(),
                "att_annotative",
                yes_no(self.flags.annotative),
            ),
            if self.flags.constant {
                ro(t!("Prompt").as_ref(), "att_prompt", self.prompt.clone())
            } else {
                row(
                    t!("Prompt").as_ref(),
                    "att_prompt",
                    PropValue::PlainText(self.prompt.clone()),
                )
            },
            row(
                t!("Value").as_ref(),
                "att_default",
                PropValue::PlainText(self.default_value.clone()),
            ),
            row(
                t!("Style").as_ref(),
                "att_style",
                PropValue::Choice {
                    selected: if self.text_style.trim().is_empty() {
                        "Standard".into()
                    } else {
                        self.text_style.clone()
                    },
                    options: text_style_names.to_vec(),
                },
            ),
            if self.is_multiline {
                ro(
                    t!("Justify").as_ref(),
                    "att_justify",
                    t!(justify_label(self)).into_owned(),
                )
            } else {
                row(
                    t!("Justify").as_ref(),
                    "att_justify",
                    PropValue::Choice {
                        selected: justify_label(self).to_string(),
                        options: JUSTIFY_OPTIONS.into_iter().map(str::to_string).collect(),
                    },
                )
            },
            // Fixed by the style when the style fixes its height.
            crate::entities::common::text_height_prop(
                t!("Height").as_ref(),
                "att_h",
                self.height,
                &self.text_style,
                true,
            ),
            edit_angle(
                t!("Rotation").as_ref(),
                "att_rot",
                self.rotation.to_degrees(),
            ),
            edit_factor(t!("Width factor").as_ref(), "att_wf", self.width_factor),
            edit_angle(
                t!("Obliquing").as_ref(),
                "att_ob",
                self.oblique_angle.to_degrees(),
            ),
            ro(
                t!("Direction").as_ref(),
                "att_direction",
                t!("By style").into_owned(),
            ),
            if self.is_multiline {
                edit(
                    t!("Boundary width").as_ref(),
                    "att_bwidth",
                    self.embedded_mtext
                        .as_ref()
                        .map_or(0.0, |m| m.rectangle_width),
                )
            } else {
                ro(t!("Boundary width").as_ref(), "att_bwidth", String::new())
            },
            alignment(t!("Text alignment X"), "att_ax", self.alignment_point.x),
            alignment(t!("Text alignment Y"), "att_ay", self.alignment_point.y),
            alignment(t!("Text alignment Z"), "att_az", self.alignment_point.z),
        ];
        vec![
            PropSection {
                title: t!("Text").into_owned(),
                props: text_props,
            },
            PropSection {
                title: t!("Misc").into_owned(),
                props: vec![
                    row(
                        t!("Upside down").as_ref(),
                        "att_upside_down",
                        yes_no(self.text_generation_flags & 0x4 != 0),
                    ),
                    row(
                        t!("Backward").as_ref(),
                        "att_backward",
                        yes_no(self.text_generation_flags & 0x2 != 0),
                    ),
                    row(
                        t!("Invisible").as_ref(),
                        "att_invisible",
                        yes_no(self.flags.invisible),
                    ),
                    row(
                        t!("Constant").as_ref(),
                        "att_constant",
                        yes_no(self.flags.constant),
                    ),
                    row(
                        t!("Verify").as_ref(),
                        "att_verify",
                        yes_no(self.flags.verify),
                    ),
                    row(
                        t!("Preset").as_ref(),
                        "att_preset",
                        yes_no(self.flags.preset),
                    ),
                    row(
                        t!("Multiple lines").as_ref(),
                        "att_multiline",
                        yes_no(self.is_multiline),
                    ),
                    row(
                        t!("Lock position").as_ref(),
                        "att_lock_pos",
                        yes_no(self.lock_position || self.flags.locked_position),
                    ),
                ],
            },
        ]
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        if validate_definition_property(field, value).is_err() {
            return;
        }
        match field {
            "att_tag" => self.tag = value.trim().to_uppercase(),
            "att_prompt" if !self.flags.constant => self.prompt = value.to_string(),
            "att_default" => {
                self.default_value = value.to_string();
                if let Some(m) = self.embedded_mtext.as_mut() {
                    m.value = value.to_string();
                }
            }
            "att_style" => {
                self.text_style = value.to_string();
                if let Some(m) = self.embedded_mtext.as_mut() {
                    m.style = value.to_string();
                }
            }
            "att_annotative" => self.flags.annotative = is_yes(value),
            "att_invisible" => self.flags.invisible = is_yes(value),
            "att_constant" => {
                self.flags.constant = is_yes(value);
                if self.flags.constant {
                    self.prompt.clear();
                }
            }
            "att_verify" => self.flags.verify = is_yes(value),
            "att_preset" => self.flags.preset = is_yes(value),
            "att_lock_pos" => {
                self.lock_position = is_yes(value);
                self.flags.locked_position = self.lock_position;
            }
            "att_upside_down" => {
                self.text_generation_flags = set_bit(self.text_generation_flags, 0x4, is_yes(value))
            }
            "att_backward" => {
                self.text_generation_flags = set_bit(self.text_generation_flags, 0x2, is_yes(value))
            }
            "att_multiline" => set_multiline(self, is_yes(value)),
            "att_justify" => {
                let Some((h, v)) = parse_justify(value) else {
                    return;
                };
                let was_two_point = is_two_point(self);
                self.horizontal_alignment = h;
                self.vertical_alignment = v;
                if is_plain_left(self) {
                    return;
                }
                // The text stays where it is: the baseline start is kept and
                // the alignment point moves to the new anchor.
                if !is_two_point(self) {
                    let (dx, dy) = justify_offset(&definition_run(self))
                        .map_or((0.0, 0.0), |o| rotate(self, o));
                    let s = self.insertion_point;
                    self.alignment_point = Vector3::new(s.x + dx, s.y + dy, s.z);
                    return;
                }
                let span = (self.alignment_point.x - self.insertion_point.x)
                    .hypot(self.alignment_point.y - self.insertion_point.y);
                if !was_two_point || span < 1.0e-9 {
                    // A baseline as long as the tag.
                    let length = justify_offset(&definition_run(self))
                        .map_or(self.height, |(advance, _)| advance);
                    let (sin, cos) = self.rotation.sin_cos();
                    self.alignment_point = Vector3::new(
                        self.insertion_point.x + cos * length,
                        self.insertion_point.y + sin * length,
                        self.insertion_point.z,
                    );
                }
            }
            _ => {
                let kind = match field {
                    "att_rot" | "att_ob" => PropKind::Angle,
                    "att_wf" => PropKind::Factor,
                    _ => PropKind::Length,
                };
                let Some(v) = parse_prop(value, kind) else {
                    return;
                };
                match field {
                    "att_ax" => self.alignment_point.x = v,
                    "att_ay" => self.alignment_point.y = v,
                    "att_az" => self.alignment_point.z = v,
                    "att_h" => {
                        self.height = v;
                        if let Some(m) = self.embedded_mtext.as_mut() {
                            m.height = v;
                        }
                    }
                    "att_rot" => {
                        self.rotation = v.to_radians();
                        if let Some(m) = self.embedded_mtext.as_mut() {
                            m.rotation = self.rotation;
                        }
                    }
                    "att_wf" => self.width_factor = v,
                    "att_ob" => self.oblique_angle = v.to_radians(),
                    "att_bwidth" if v >= 0.0 => {
                        if let Some(m) = self.embedded_mtext.as_mut() {
                            m.rectangle_width = v;
                        }
                    }
                    _ => {}
                }
            }
        }
        // A one-point justified definition keeps its stored baseline start in
        // step with the anchor, height, style and rotation.
        if !is_plain_left(self) && !is_two_point(self) {
            self.insertion_point = definition_text_start(self);
        }
    }
}

impl Transformable for AttributeDefinition {
    fn apply_transform(&mut self, t: &EntityTransform) {
        let normal = self.normal;
        transform::apply_ocs_entity_transform(self, t, normal, |entity, p1, p2| {
            transform::reflect_xy_point(
                &mut entity.insertion_point.x,
                &mut entity.insertion_point.y,
                p1,
                p2,
            );
            transform::reflect_xy_point(
                &mut entity.alignment_point.x,
                &mut entity.alignment_point.y,
                p1,
                p2,
            );
            let line_angle = (p2.y - p1.y).atan2(p2.x - p1.x);
            entity.rotation = 2.0 * line_angle - entity.rotation;
            entity.oblique_angle = -entity.oblique_angle;
            // The embedded MTEXT of a multi-line attribute goes with it.
            if let Some(m) = entity.embedded_mtext.as_mut() {
                transform::reflect_xy_point(
                    &mut m.insertion_point.x,
                    &mut m.insertion_point.y,
                    p1,
                    p2,
                );
                m.rotation = entity.rotation;
            }
        });
    }
}

// ── AttributeEntity ───────────────────────────────────────────────────────────

/// The laid-out character cells of a multi-line (MTEXT) attribute, the
/// point they are relative to and the layout rotation; `None` for a
/// single-line attribute.
pub fn attribute_cells(
    a: &AttributeEntity,
    document: &document::Document,
) -> Option<AttrCells> {
    let mut out = None;
    build_attr_layout(attr_inputs(a), document, Some(&mut out));
    out
}

fn attr_inputs(a: &AttributeEntity) -> AttrTextInputs<'_> {
    AttrTextInputs {
        value: &a.value,
        insertion_point: a.insertion_point,
        alignment_point: a.alignment_point,
        height: a.height,
        rotation: a.rotation,
        width_factor: a.width_factor,
        oblique_angle: a.oblique_angle,
        text_style: &a.text_style,
        layer: &a.common.layer,
        text_generation_flags: a.text_generation_flags,
        horizontal_alignment: a.horizontal_alignment,
        vertical_alignment: a.vertical_alignment,
        normal: a.normal,
        mtext_flag: a.mtext_flag,
        is_multiline: a.is_multiline,
        line_count: a.line_count,
        rectangle_width: a.embedded_mtext.as_ref().map_or(0.0, |m| m.rectangle_width),
        extents: embedded_extents(a.embedded_mtext.as_deref()),
        embedded: embedded_anchor(a),
    }
}

fn embedded_extents(mtext: Option<&document::entities::MText>) -> [f64; 2] {
    mtext.map_or([0.0; 2], |m| [m.extents_width, m.extents_height])
}

/// The point and attachment of a multi-line attribute's embedded MTEXT.
fn embedded_anchor(
    a: &AttributeEntity,
) -> Option<(Vector3, document::entities::mtext::AttachmentPoint)> {
    a.embedded_mtext
        .as_ref()
        .filter(|_| {
            matches!(
                a.mtext_flag,
                MTextFlag::MultiLine | MTextFlag::ConstantMultiLine
            )
        })
        .map(|m| (m.insertion_point, m.attachment_point))
}

impl RenderConvertible for AttributeEntity {
    fn to_render(&self, document: &document::Document) -> Option<RenderEntity> {
        Some(build_attr_render(
            AttrTextInputs {
                value: &self.value,
                insertion_point: self.insertion_point,
                alignment_point: self.alignment_point,
                height: self.height,
                rotation: self.rotation,
                width_factor: self.width_factor,
                oblique_angle: self.oblique_angle,
                text_style: &self.text_style,
                layer: &self.common.layer,
                text_generation_flags: self.text_generation_flags,
                horizontal_alignment: self.horizontal_alignment,
                vertical_alignment: self.vertical_alignment,
                normal: self.normal,
                mtext_flag: self.mtext_flag,
                is_multiline: self.is_multiline,
                line_count: self.line_count,
                rectangle_width: self
                    .embedded_mtext
                    .as_ref()
                    .map_or(0.0, |m| m.rectangle_width),
                extents: embedded_extents(self.embedded_mtext.as_deref()),
                embedded: embedded_anchor(self),
            },
            document,
        ))
    }
}

impl Grippable for AttributeEntity {
    fn grips(&self) -> Vec<GripDef> {
        if self.lock_position || self.flags.locked_position {
            return vec![];
        }
        vec![square_grip(
            0,
            glam::DVec3::new(
                self.insertion_point.x,
                self.insertion_point.y,
                self.insertion_point.z,
            ),
        )]
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if grip_id != 0 || self.lock_position || self.flags.locked_position {
            return;
        }
        let delta = match apply {
            GripApply::Translate(delta) => delta,
            GripApply::Absolute(target) => target - dv(self.insertion_point),
        };
        shift(&mut self.insertion_point, delta);
        shift(&mut self.alignment_point, delta);
        if let Some(mtext) = self.embedded_mtext.as_mut() {
            shift(&mut mtext.insertion_point, delta);
        }
    }
}

impl PropertyEditable for AttributeEntity {
    fn geometry_properties(&self, text_style_names: &[String]) -> Vec<PropSection> {
        vec![
            PropSection {
                title: t!("Text").into_owned(),
                props: vec![
                    Property {
                        label: t!("Tag").into_owned(),
                        field: "atte_tag",
                        value: PropValue::PlainText(self.tag.clone()),
                    },
                    ro(t!("Prompt").as_ref(), "atte_prompt", String::new()),
                    Property {
                        label: t!("Value").into_owned(),
                        field: "atte_val",
                        value: PropValue::PlainText(self.value.clone()),
                    },
                    Property {
                        label: t!("Style").into_owned(),
                        field: "atte_style",
                        value: PropValue::Choice {
                            selected: if self.text_style.trim().is_empty() {
                                "Standard".into()
                            } else {
                                self.text_style.clone()
                            },
                            options: text_style_names.to_vec(),
                        },
                    },
                    Property {
                        label: t!("Justify").into_owned(),
                        field: "atte_halign",
                        value: PropValue::Choice {
                            selected: halign_str(self.horizontal_alignment).to_string(),
                            options: ["Left", "Center", "Right", "Aligned", "Middle", "Fit"]
                                .into_iter()
                                .map(str::to_string)
                                .collect(),
                        },
                    },
                    Property {
                        label: t!("V-Align").into_owned(),
                        field: "atte_valign",
                        value: PropValue::Choice {
                            selected: valign_str(self.vertical_alignment).to_string(),
                            options: ["Baseline", "Bottom", "Middle", "Top"]
                                .into_iter()
                                .map(str::to_string)
                                .collect(),
                        },
                    },
                    ro(
                        t!("Annotative").as_ref(),
                        "atte_annotative",
                        bool_yn(self.flags.annotative),
                    ),
                    // Fixed by the style when the style fixes its height.
                    crate::entities::common::text_height_prop(
                        t!("Height").as_ref(),
                        "atte_h",
                        self.height,
                        &self.text_style,
                        true,
                    ),
                    edit_angle(
                        t!("Rotation").as_ref(),
                        "atte_rot",
                        self.rotation.to_degrees(),
                    ),
                    edit_factor(t!("Width factor").as_ref(), "atte_wf", self.width_factor),
                    edit_angle(
                        t!("Obliquing").as_ref(),
                        "atte_ob",
                        self.oblique_angle.to_degrees(),
                    ),
                    edit(
                        t!("Text alignment X").as_ref(),
                        "atte_ax",
                        self.alignment_point.x,
                    ),
                    edit(
                        t!("Text alignment Y").as_ref(),
                        "atte_ay",
                        self.alignment_point.y,
                    ),
                    edit(
                        t!("Text alignment Z").as_ref(),
                        "atte_az",
                        self.alignment_point.z,
                    ),
                    ro(
                        t!("Boundary width").as_ref(),
                        "atte_field_len",
                        self.field_length.to_string(),
                    ),
                ],
            },
            PropSection {
                title: t!("Geometry").into_owned(),
                props: vec![
                    edit(t!("Position X").as_ref(), "atte_ix", self.insertion_point.x),
                    edit(t!("Position Y").as_ref(), "atte_iy", self.insertion_point.y),
                    edit(t!("Position Z").as_ref(), "atte_iz", self.insertion_point.z),
                ],
            },
            PropSection {
                title: t!("Misc").into_owned(),
                props: vec![
                    ro(
                        t!("Upside down").as_ref(),
                        "atte_upside_down",
                        bool_yn(self.text_generation_flags & 0x4 != 0),
                    ),
                    ro(
                        t!("Backward").as_ref(),
                        "atte_backward",
                        bool_yn(self.text_generation_flags & 0x2 != 0),
                    ),
                    ro(
                        t!("Invisible").as_ref(),
                        "atte_invisible",
                        bool_yn(self.flags.invisible),
                    ),
                    ro(
                        t!("Multiple lines").as_ref(),
                        "atte_mtext_flag",
                        mtext_flag_str(self.mtext_flag),
                    ),
                    ro(
                        t!("Constant").as_ref(),
                        "atte_constant",
                        bool_yn(self.flags.constant),
                    ),
                    ro(
                        t!("Verify").as_ref(),
                        "atte_verify",
                        bool_yn(self.flags.verify),
                    ),
                    ro(
                        t!("Preset").as_ref(),
                        "atte_preset",
                        bool_yn(self.flags.preset),
                    ),
                    ro(
                        t!("Lock position").as_ref(),
                        "atte_lock_pos",
                        bool_yn(self.lock_position),
                    ),
                ],
            },
        ]
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        if field == "atte_tag" {
            self.tag = value.to_string();
            return;
        }
        if field == "atte_val" {
            if !self.flags.constant {
                self.value = value.to_string();
            }
            return;
        }
        if field == "atte_style" {
            self.text_style = value.to_string();
            return;
        }
        if field == "atte_halign" {
            if let Some(a) = parse_halign(value) {
                self.horizontal_alignment = a;
                attach_embedded_text(self);
            }
            return;
        }
        if field == "atte_valign" {
            if let Some(a) = parse_valign(value) {
                self.vertical_alignment = a;
                attach_embedded_text(self);
            }
            return;
        }
        let kind = match field {
            "atte_rot" | "atte_ob" => PropKind::Angle,
            "atte_wf" => PropKind::Factor,
            _ => PropKind::Length,
        };
        let Some(v) = parse_prop(value, kind) else {
            return;
        };
        // The embedded MTEXT of a multi-line attribute is what is drawn: it
        // moves, turns and grows with the attribute.
        let before = (self.insertion_point, self.alignment_point);
        match field {
            "atte_ix" => self.insertion_point.x = v,
            "atte_iy" => self.insertion_point.y = v,
            "atte_iz" => self.insertion_point.z = v,
            "atte_ax" => self.alignment_point.x = v,
            "atte_ay" => self.alignment_point.y = v,
            "atte_az" => self.alignment_point.z = v,
            "atte_h" if v > 0.0 => {
                self.height = v;
                if let Some(m) = self.embedded_mtext.as_mut() {
                    m.height = v;
                }
            }
            "atte_rot" => {
                self.rotation = v.to_radians();
                if let Some(m) = self.embedded_mtext.as_mut() {
                    m.rotation = self.rotation;
                }
            }
            "atte_wf" if v.abs() > 1e-9 => self.width_factor = v,
            "atte_ob" => self.oblique_angle = v.to_radians(),
            _ => {}
        }
        // A justified attribute is placed by its alignment point, a
        // left/baseline one by its insertion point; the embedded MTEXT
        // follows that one. Its point is WCS, the attribute's OCS.
        let justified = !(matches!(self.horizontal_alignment, AHA::Left)
            && matches!(self.vertical_alignment, AVA::Baseline));
        let (was, now) = if justified {
            (before.1, self.alignment_point)
        } else {
            (before.0, self.insertion_point)
        };
        let n = (self.normal.x, self.normal.y, self.normal.z);
        let (dx, dy, dz) =
            transform::ocs_point_to_wcs((now.x - was.x, now.y - was.y, now.z - was.z), n);
        if let Some(m) = self.embedded_mtext.as_mut() {
            m.insertion_point.x += dx;
            m.insertion_point.y += dy;
            m.insertion_point.z += dz;
        }
    }
}

/// A multi-line attribute's justification is its embedded MTEXT's
/// attachment point: the column from the horizontal one, the row from the
/// vertical one (baseline as bottom).
fn attach_embedded_text(a: &mut AttributeEntity) {
    use document::entities::mtext::AttachmentPoint as AP;
    let Some(m) = a.embedded_mtext.as_mut() else {
        return;
    };
    let column = match a.horizontal_alignment {
        AHA::Left => 0,
        AHA::Center | AHA::Middle => 1,
        AHA::Right | AHA::Aligned | AHA::Fit => 2,
    };
    m.attachment_point = match (a.vertical_alignment, column) {
        (AVA::Top, 0) => AP::TopLeft,
        (AVA::Top, 1) => AP::TopCenter,
        (AVA::Top, _) => AP::TopRight,
        (AVA::Middle, 0) => AP::MiddleLeft,
        (AVA::Middle, 1) => AP::MiddleCenter,
        (AVA::Middle, _) => AP::MiddleRight,
        (_, 0) => AP::BottomLeft,
        (_, 1) => AP::BottomCenter,
        (_, _) => AP::BottomRight,
    };
}

impl Transformable for AttributeEntity {
    fn apply_transform(&mut self, t: &EntityTransform) {
        let normal = self.normal;
        transform::apply_ocs_entity_transform(self, t, normal, |entity, p1, p2| {
            transform::reflect_xy_point(
                &mut entity.insertion_point.x,
                &mut entity.insertion_point.y,
                p1,
                p2,
            );
            transform::reflect_xy_point(
                &mut entity.alignment_point.x,
                &mut entity.alignment_point.y,
                p1,
                p2,
            );
            let line_angle = (p2.y - p1.y).atan2(p2.x - p1.x);
            entity.rotation = 2.0 * line_angle - entity.rotation;
            entity.oblique_angle = -entity.oblique_angle;
            // The embedded MTEXT of a multi-line attribute goes with it.
            if let Some(m) = entity.embedded_mtext.as_mut() {
                transform::reflect_xy_point(
                    &mut m.insertion_point.x,
                    &mut m.insertion_point.y,
                    p1,
                    p2,
                );
                m.rotation = entity.rotation;
            }
        });
    }
}

impl crate::entities::traits::TextContent for document::entities::AttributeDefinition {
    fn text_content(&self) -> Option<String> {
        Some(self.default_value.clone())
    }
    fn replace_text(&mut self, search: &str, rep: &str) {
        let search_lc = search.to_lowercase();
        if self.default_value.to_lowercase().contains(&search_lc) {
            self.default_value = self.default_value.replace(search, rep);
        }
    }
}

impl crate::entities::traits::TextContent for document::entities::AttributeEntity {
    fn text_content(&self) -> Option<String> {
        Some(self.get_value().to_string())
    }
    fn replace_text(&mut self, search: &str, rep: &str) {
        let search_lc = search.to_lowercase();
        let cur = self.get_value().to_string();
        if cur.to_lowercase().contains(&search_lc) {
            self.set_value(cur.replace(search, rep));
        }
    }
}

#[cfg(test)]
mod generation_flag_tests {
    use super::*;

    /// The run of a one-line attribute: where it starts and ends along x, and
    /// whether its letters stand up.
    fn run(attribute: &AttributeEntity) -> (f64, f64, bool) {
        let document = document::Document::new();
        let rendered = attribute.to_render(&document).expect("attribute render");
        let RenderObject::Text(strokes) = rendered.object else {
            panic!("attribute must render as text");
        };
        let run = strokes[0].run.as_ref().expect("glyph run");
        let bounds = text_local_bounds(&run.font, "ABC", run.height, 1.0, 0.0).expect("bounds");
        let (start, cos) = (strokes[0].origin[0], run.rotation.cos() as f64);
        assert!(run.rotation.sin().abs() < 1.0e-5);
        (start, start + (bounds.advance * run.width_factor) as f64 * cos, cos > 0.0)
    }

    /// Group 71 = 4 mirrors an attribute over its baseline, 2 along it, and
    /// neither moves it off its alignment point.
    #[test]
    fn upside_down_and_backward_attributes_stay_on_their_point() {
        let near = |a: f64, b: f64| (a - b).abs() < 1.0e-3;
        let mut a = AttributeEntity::new("NOTA".into(), "ABC".into());
        a.height = 2.5;
        a.insertion_point = Vector3::new(10.0, 20.0, 0.0);
        a.alignment_point = Vector3::new(10.0, 20.0, 0.0);
        let width = {
            let (start, end, up) = run(&a);
            assert!(near(start, 10.0) && end > start && up);
            end - start
        };
        for (flags, along, up) in [(2, -1.0, true), (4, 1.0, false), (6, -1.0, false)] {
            a.text_generation_flags = flags;
            a.horizontal_alignment = AHA::Left;
            let (start, end, stands) = run(&a);
            assert!(near(start, 10.0) && near(end, 10.0 + along * width), "{flags}: {start}..{end}");
            assert_eq!(stands, up, "{flags}");

            a.horizontal_alignment = AHA::Center;
            let (start, end, _) = run(&a);
            assert!(near((start + end) * 0.5, 10.0), "{flags}: {start}..{end}");

            a.horizontal_alignment = AHA::Right;
            let (_, end, _) = run(&a);
            assert!(near(end, 10.0), "{flags}: ..{end}");
        }

        // Aligned upside-down text runs from the first point to the second.
        a.text_generation_flags = 4;
        a.horizontal_alignment = AHA::Aligned;
        a.alignment_point = Vector3::new(40.0, 20.0, 0.0);
        let (start, end, up) = run(&a);
        assert!(near(start, 10.0) && !up, "{start}..{end}");
        assert!(end > 30.0, "{start}..{end}");
    }
}

#[cfg(test)]
mod multiline_placement_tests {
    use super::*;
    use document::entities::mtext::AttachmentPoint;

    const H: f64 = 2.5;

    /// A two-line attribute whose own alignment is `h` / `v` at `at` (and
    /// `align` for the alignment point), its embedded MTEXT at `text_at` by
    /// `attachment`.
    fn attribute(
        at: Vector3,
        h: AHA,
        v: AVA,
        align: Vector3,
        text_at: Vector3,
        attachment: AttachmentPoint,
    ) -> AttributeEntity {
        let value = "ROW ONE\\PROW TWO";
        let mut a = AttributeEntity::new("NOTA".into(), value.into());
        a.height = H;
        a.insertion_point = at;
        a.alignment_point = align;
        a.horizontal_alignment = h;
        a.vertical_alignment = v;
        a.is_multiline = true;
        a.mtext_flag = MTextFlag::MultiLine;
        let mut text = document::entities::MText::with_value(value, text_at);
        text.height = H;
        // No wrap width: each paragraph is one line.
        text.rectangle_width = 0.0;
        text.attachment_point = attachment;
        a.embedded_mtext = Some(Box::new(text));
        a
    }

    fn top_left(text_at: Vector3) -> AttributeEntity {
        let p = Vector3::new(0.0, 0.0, 0.0);
        attribute(
            p,
            AHA::Left,
            AVA::Baseline,
            p,
            text_at,
            AttachmentPoint::TopLeft,
        )
    }

    /// Start of the first line's baseline, as drawn.
    fn first_baseline(a: &AttributeEntity) -> [f64; 2] {
        let document = document::Document::new();
        let RenderObject::Text(strokes) = a.to_render(&document).expect("text").object else {
            panic!("an attribute renders as text")
        };
        // The first line is the highest baseline; it starts at its leftmost run.
        let runs: Vec<[f64; 2]> = strokes
            .iter()
            .filter(|s| s.run.is_some())
            .map(|s| s.origin)
            .collect();
        let top = runs.iter().map(|o| o[1]).fold(f64::NEG_INFINITY, f64::max);
        let start = runs
            .iter()
            .filter(|o| (o[1] - top).abs() < 1e-6)
            .map(|o| o[0])
            .fold(f64::INFINITY, f64::min);
        assert!(start.is_finite(), "the first line is drawn");
        [start, top]
    }

    fn assert_near(got: [f64; 2], want: [f64; 2], what: &str) {
        assert!(
            (got[0] - want[0]).abs() < 0.3 && (got[1] - want[1]).abs() < 0.3,
            "{what}: the first line starts at {got:?}, not at {want:?}"
        );
    }

    #[test]
    fn a_multiline_attribute_hangs_from_its_embedded_text_corner() {
        // Left/Baseline alignment, embedded MTEXT top left at the same
        // point: the text hangs below it, its first baseline one height down.
        let a = top_left(Vector3::new(0.0, 0.0, 0.0));
        assert_near(first_baseline(&a), [0.0, -H], "top left");
    }

    #[test]
    fn a_multiline_attribute_sits_at_its_embedded_text_point() {
        // The embedded MTEXT 10 units above the attribute's own point.
        let a = top_left(Vector3::new(0.0, 10.0, 0.0));
        assert_near(first_baseline(&a), [0.0, 10.0 - H], "embedded point");
    }

    #[test]
    fn a_multiline_attribute_takes_the_embedded_attachment_not_its_alignment() {
        // Right/Top at (30, 0); the embedded MTEXT top left at the origin.
        let p = Vector3::new(0.0, 0.0, 0.0);
        let a = attribute(
            p,
            AHA::Right,
            AVA::Top,
            Vector3::new(30.0, 0.0, 0.0),
            p,
            AttachmentPoint::TopLeft,
        );
        assert_near(first_baseline(&a), [0.0, -H], "own alignment ignored");
    }

    #[test]
    fn moving_a_multiline_attribute_in_properties_moves_its_text() {
        let mut a = top_left(Vector3::new(0.0, 0.0, 0.0));
        a.apply_geom_prop("atte_ix", "5");
        a.apply_geom_prop("atte_iy", "7");
        assert_near(first_baseline(&a), [5.0, 7.0 - H], "moved");
    }

    #[test]
    fn mirroring_a_multiline_attribute_mirrors_its_text_point() {
        let mut a = top_left(Vector3::new(0.0, 0.0, 0.0));
        a.apply_transform(&EntityTransform::Mirror {
            p1: glam::DVec3::new(10.0, -5.0, 0.0),
            p2: glam::DVec3::new(10.0, 5.0, 0.0),
            working_normal: glam::DVec3::Z,
        });
        let at = a.embedded_mtext.as_ref().expect("embedded").insertion_point;
        assert!(
            (at.x - 20.0).abs() < 1e-9 && at.y.abs() < 1e-9,
            "the embedded text point stays at {at:?}, not mirrored to (20, 0)"
        );
    }
}

#[cfg(test)]
mod wrapping_tests {
    use super::*;

    #[test]
    fn multiline_attribute_uses_embedded_boundary_width() {
        let document = document::Document::new();
        let mut attribute = AttributeEntity::new("TITLE".into(), "Alpha Beta Gamma Delta".into());
        attribute.mtext_flag = MTextFlag::MultiLine;
        attribute.is_multiline = true;
        let mut mtext = document::entities::MText::new();
        mtext.rectangle_width = 15.0;
        attribute.embedded_mtext = Some(Box::new(mtext));
        let rendered = attribute.to_render(&document).expect("attribute render");
        let RenderObject::Text(strokes) = rendered.object else {
            panic!("attribute must render as text");
        };
        let baseline = strokes.first().expect("text runs").origin[1];
        assert!(strokes
            .iter()
            .any(|stroke| (stroke.origin[1] - baseline).abs() > 1.0));
        let layout = attribute_cells(&attribute, &document).expect("multiline cells");
        let min_y = layout
            .0
            .iter()
            .map(|cell| cell.ymin)
            .fold(f32::INFINITY, f32::min);
        let max_y = layout
            .0
            .iter()
            .map(|cell| cell.ymin)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_y - min_y > attribute.height as f32,
            "defined width must produce multiple baselines: {min_y}..{max_y}"
        );
    }

    #[test]
    fn fixed_height_style_marks_attribute_definition_height_readonly_with_tooltip() {
        let mut document = document::Document::new();
        let mut fixed = document::tables::TextStyle::new("VL_h 1 annot");
        fixed.height = 0.1;
        let _ = document.text_styles.add(fixed);
        crate::entities::common::set_fixed_text_heights(&document);

        let mut def = AttributeDefinition::new("H".into(), "".into(), "H".into());
        def.text_style = "VL_h 1 annot".into();
        def.height = 0.1;

        let sections = def.geometry_properties(&["VL_h 1 annot".into(), "Standard".into()]);
        let row = sections
            .iter()
            .flat_map(|s| s.props.iter())
            .find(|p| p.field == "att_h")
            .expect("att_h row");
        match &row.value {
            PropValue::ReadOnlyWithTooltip { tooltip, .. } => {
                assert!(tooltip.contains("VL_h 1 annot"), "tooltip: {tooltip}");
                assert!(tooltip.contains("STYLE"), "tooltip: {tooltip}");
            }
            other => panic!("expected ReadOnlyWithTooltip, got {other:?}"),
        }

        // Switching to a variable-height style makes Height editable again.
        def.text_style = "Standard".into();
        let sections = def.geometry_properties(&["VL_h 1 annot".into(), "Standard".into()]);
        let row = sections
            .iter()
            .flat_map(|s| s.props.iter())
            .find(|p| p.field == "att_h")
            .expect("att_h row");
        assert!(matches!(row.value, PropValue::EditNumber(..)));
    }
}

#[cfg(test)]
mod inline_bylayer_tests {
    use super::*;
    use crate::entities::text_support::{resolve_inline_color, InlineColor};

    #[test]
    fn inline_bylayer_run_of_a_multiline_attribute_takes_the_layer_colour() {
        // A cyan multi-line attribute on a red layer whose value is `\C256;`
        // (ByLayer): that run is drawn in the layer's red.
        let mut document = document::Document::new();
        let mut layer = document::tables::Layer::new("ROJO");
        layer.color = document::types::Color::Index(1);
        document.layers.add(layer).unwrap();
        let mut attribute = AttributeEntity::new("NOTA".into(), r"{\C256;BYLAYER} TEXT".into());
        attribute.height = 2.5;
        attribute.mtext_flag = MTextFlag::MultiLine;
        attribute.is_multiline = true;
        attribute.common.layer = "ROJO".to_string();
        attribute.common.color = document::types::Color::Index(4);

        let RenderObject::Text(strokes) = attribute.to_render(&document).expect("text").object
        else {
            panic!("an attribute renders as text")
        };
        let red = resolve_inline_color(&InlineColor::Aci(1), None);
        let runs: Vec<_> = strokes
            .iter()
            .filter_map(|s| s.run.as_ref().map(|r| (r.text.clone(), s.color)))
            .collect();
        assert!(
            runs.iter()
                .any(|(text, c)| text.contains("BYLAYER") && *c == red),
            "the `\\C256;` run is not in the layer's red: {runs:?}"
        );
        assert!(
            runs.iter()
                .any(|(text, c)| text.contains("TEXT") && c.is_none()),
            "the rest keeps the attribute's colour: {runs:?}"
        );
    }
}
