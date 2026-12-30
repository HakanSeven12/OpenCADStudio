use document::entities::attribute_definition::{
    HorizontalAlignment as AHA, MTextFlag, VerticalAlignment as AVA,
};
use document::entities::{AttributeDefinition, AttributeEntity};
use document::types::Vector3;

use crate::entities::common::{
    edit_angle_prop as edit_angle, edit_factor_prop as edit_factor, edit_prop as edit, parse_prop,
    ro_prop as ro, square_grip, text_style, PropKind,
};
use crate::entities::single_line::LineSpec;
use crate::entities::text_support::{
    layout_mtext_as_stored, resolve_text_style, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
};
use crate::entities::traits::{Grippable, PropertyEditable, RenderConvertible, Transformable};
use crate::entities::transform::EntityTransform;
use crate::display::render_entity::{RenderEntity, RenderObject, TextShape, TextStroke};
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};
use crate::display::wire_model::SnapHint;
use crate::entities::transform;
use crate::t;

// ── Shared helpers ────────────────────────────────────────────────────────────

/// Bundle of the fields both attribute kinds carry. Lets the render builder
/// stay generic over ATTDEF vs ATTRIB.
struct AttrTextInputs<'a> {
    line: LineSpec<'a>,
    text_style: &'a str,
    /// The layer whose colour a `\C256;` (ByLayer) run takes.
    layer: &'a str,
    normal: Vector3,
    mtext_flag: MTextFlag,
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

/// Laid-out character cells of a multi-line (MTEXT) attribute: the layout's
/// glyph boxes, of which `local` is where they are drawn, the point they are
/// relative to and the layout rotation.
pub type AttrCells = (Vec<crate::entities::text_support::GlyphBox>, [f64; 2], f32);

fn build_attr_render(input: AttrTextInputs<'_>, document: &document::Document) -> RenderEntity {
    build_attr_layout(input, document, None)
}

/// [`build_attr_render`], also handing back a multi-line attribute's
/// character cells in `cells` (left `None` for a single-line one).
fn build_attr_layout(
    input: AttrTextInputs<'_>,
    document: &document::Document,
    cells: Option<&mut Option<AttrCells>>,
) -> RenderEntity {
    let line = input.line;
    let at = line.insertion;
    let normal = (input.normal.x, input.normal.y, input.normal.z);
    let (x, y, z) = transform::ocs_point_to_wcs((at.x, at.y, at.z), normal);
    let style = resolve_text_style(input.text_style, document);
    let strokes = match input.mtext_flag {
        MTextFlag::SingleLine => single_line_strokes(&line, &style, input.normal),
        MTextFlag::MultiLine | MTextFlag::ConstantMultiLine => {
            multiline_strokes(&input, style, document, cells)
        }
    };
    RenderEntity {
        pick_tris: Vec::new(),
        object: RenderObject::Text(strokes),
        snap_pts: vec![(glam::DVec3::new(x, y, z), SnapHint::Insertion)],
        tangent_geoms: vec![],
        key_vertices: vec![],
        fill_tris: vec![],
    }
}

/// A single-line attribute, drawn as a TEXT. A line feed in its value (one
/// that a program put there) starts a line of its own.
fn single_line_strokes(
    line: &LineSpec<'_>,
    style: &ResolvedTextStyle,
    normal: Vector3,
) -> Vec<TextStroke> {
    let mut line = *line;
    let values: Vec<&str> = line.value.split('\n').map(|v| v.trim_end_matches('\r')).collect();
    if values.len() > 1 && line.has_two_points() {
        // The longest line fills the room between the points, and the others
        // take its size.
        let sizes = values.iter().map(|value| {
            let placed = LineSpec { value, ..line }.place(style, 1.0);
            [placed.height, placed.width_factor.abs()]
        });
        let least = |a: &[f32; 2], b: &[f32; 2]| (a[0] * a[1]).total_cmp(&(b[0] * b[1]));
        if let Some([height, width]) = sizes.min_by(least) {
            line.rotation = line.direction(style);
            (line.height, line.width_factor) = (height.into(), width.into());
            line.justification = [0, 0];
        }
    }
    let mut strokes = Vec::new();
    for (i, value) in values.into_iter().enumerate() {
        let mut placed = LineSpec { value, ..line }.place(style, 1.0);
        let down = i as f64 * line.height * 1.4;
        let (sin, cos) = (placed.rotation as f64).sin_cos();
        placed.origin[0] += down * sin;
        placed.origin[1] -= down * cos;
        strokes.extend(placed.strokes(normal, line.insertion.z));
    }
    strokes
}

/// A multi-line attribute, laid out as an MTEXT: it reads every inline code
/// and takes no notice of a backward or upside down style.
fn multiline_strokes(
    input: &AttrTextInputs<'_>,
    style: ResolvedTextStyle,
    document: &document::Document,
    cells: Option<&mut Option<AttrCells>>,
) -> Vec<TextStroke> {
    let line = &input.line;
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
            let normal = (input.normal.x, input.normal.y, input.normal.z);
            let (x, y, z) = transform::wcs_point_to_ocs((point.x, point.y, point.z), normal);
            (h, v, Vector3::new(x, y, z))
        }
        None => {
            let [horizontal, vertical] = line.justification;
            let h = match AHA::from_value(horizontal) {
                AHA::Left => 0.0,
                AHA::Center | AHA::Middle => 0.5,
                AHA::Right | AHA::Aligned | AHA::Fit => 1.0,
            };
            let v = match AVA::from_value(vertical) {
                AVA::Top => MTextVAnchor::Top,
                AVA::Middle => MTextVAnchor::Middle,
                AVA::Baseline | AVA::Bottom => MTextVAnchor::Bottom,
            };
            let point = match line.justification {
                [0, 0] => line.insertion,
                _ => line.alignment,
            };
            (h, v, point)
        }
    };
    let rotation = line.rotation as f32;
    // Its own width factor and slant, as a single-line attribute's.
    let style = ResolvedTextStyle {
        width_factor: match line.width_factor as f32 {
            own if own.abs() > 1e-9 => own.clamp(0.01, 100.0),
            _ => style.width_factor,
        },
        oblique_angle: line.oblique as f32,
        ..style
    };
    let opts = MTextRenderOpts {
        layer_color: crate::entities::text_support::layer_inline_color(input.layer, document),
        // Not an MTEXT: text in a fixed box, never columnar.
        columns: Default::default(),
        value: line.value,
        insertion: [anchor_pt.x, anchor_pt.y, anchor_pt.z],
        height: line.height as f32,
        rect_w: input.rectangle_width as f32,
        rotation,
        style: &style,
        attach_h_anchor,
        v_anchor,
        line_spacing_factor: 1.0,
        exact_line_spacing: false,
        rectangle_height: 0.0,
        vertical_text: false,
        want_glyph_boxes: cells.is_some(),
        break_long_words: false,
    };
    let mut layout = layout_mtext_as_stored(&opts, &input.extents);
    let anchor = [anchor_pt.x, anchor_pt.y];
    // Its own backward flag (group 71) mirrors it whole, end for end.
    if line.flags & 2 != 0 {
        for stroke in &mut layout.strokes {
            mirror_stroke(stroke, anchor, rotation);
        }
        for cell in &mut layout.glyph_boxes {
            let [left, bottom, right, top] = cell.local;
            cell.local = [-right, bottom, -left, top];
        }
    }
    if let Some(out) = cells {
        *out = Some((layout.glyph_boxes, anchor, rotation));
    }
    layout.strokes
}

/// Mirrors a piece of text laid out along `rotation` end for end about `at`.
fn mirror_stroke(stroke: &mut TextStroke, at: [f64; 2], rotation: f32) {
    let (sin, cos) = (2.0 * rotation as f64).sin_cos();
    // The mirror line crosses the text's direction.
    let mirrored = |[x, y]: [f64; 2]| [-(x * cos + y * sin), y * cos - x * sin];
    let [x, y] = mirrored([stroke.origin[0] - at[0], stroke.origin[1] - at[1]]);
    stroke.origin = [at[0] + x, at[1] + y];
    match &mut stroke.shape {
        TextShape::Run(run) => {
            run.width_factor = -run.width_factor;
            run.oblique = -run.oblique;
        }
        TextShape::Lines(lines) => {
            for point in lines.iter_mut().flatten() {
                *point = mirrored(point.map(f64::from)).map(|v| v as f32);
            }
        }
    }
}

// ── AttributeDefinition ───────────────────────────────────────────────────────

impl RenderConvertible for AttributeDefinition {
    fn to_render(&self, document: &document::Document) -> Option<RenderEntity> {
        // A definition shows its tag; the value appears only on the block
        // references (block content renders a constant one's value itself).
        Some(build_attr_render(
            AttrTextInputs {
                line: definition_line(self),
                text_style: &self.text_style,
                layer: &self.common.layer,
                normal: self.normal,
                // The tag is one line even on a multi-line definition.
                mtext_flag: MTextFlag::SingleLine,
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

pub fn is_two_point(a: &AttributeDefinition) -> bool {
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

/// The line of a definition, which shows its tag.
pub fn definition_line(a: &AttributeDefinition) -> LineSpec<'_> {
    LineSpec {
        value: &a.tag,
        insertion: a.insertion_point,
        alignment: a.alignment_point,
        height: a.height,
        rotation: a.rotation,
        width_factor: a.width_factor,
        oblique: a.oblique_angle,
        flags: a.text_generation_flags,
        justification: [a.horizontal_alignment as i16, a.vertical_alignment as i16],
    }
}

/// The line of an attribute, which shows its value.
pub fn attribute_line(a: &AttributeEntity) -> LineSpec<'_> {
    LineSpec {
        value: &a.value,
        insertion: a.insertion_point,
        alignment: a.alignment_point,
        height: a.height,
        rotation: a.rotation,
        width_factor: a.width_factor,
        oblique: a.oblique_angle,
        flags: a.text_generation_flags,
        justification: [a.horizontal_alignment as i16, a.vertical_alignment as i16],
    }
}

/// The baseline start a justified attribute stores as its insertion point.
fn line_start(line: LineSpec<'_>, style: &ResolvedTextStyle) -> Vector3 {
    let [x, y] = line.place(style, 1.0).origin;
    Vector3::new(x, y, line.alignment.z)
}

/// The baseline start a justified definition stores as its insertion point.
pub fn definition_text_start(a: &AttributeDefinition) -> Vector3 {
    definition_text_start_in(a, &text_style(&a.text_style))
}

/// [`definition_text_start`] for an attribute, measured on its value.
pub fn attribute_text_start(a: &AttributeEntity) -> Vector3 {
    attribute_text_start_in(a, &text_style(&a.text_style))
}

/// [`definition_text_start`] measured in `style`, the definition's style as
/// its drawing resolves it. For callers away from the thread whose styles were
/// seeded from that drawing, such as a save worker.
pub fn definition_text_start_in(a: &AttributeDefinition, style: &ResolvedTextStyle) -> Vector3 {
    line_start(definition_line(a), style)
}

/// [`attribute_text_start`] measured in `style`, as
/// [`definition_text_start_in`].
pub fn attribute_text_start_in(a: &AttributeEntity, style: &ResolvedTextStyle) -> Vector3 {
    line_start(attribute_line(a), style)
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
                let span = (self.alignment_point.x - self.insertion_point.x)
                    .hypot(self.alignment_point.y - self.insertion_point.y);
                if is_two_point(self) && was_two_point && span >= 1.0e-9 {
                    return;
                }
                // The text stays where it is: the baseline start is kept and
                // the alignment point moves to the new anchor.
                let line = LineSpec {
                    justification: [0, 0],
                    ..definition_line(self)
                };
                let placed = line.place(&text_style(&self.text_style), 1.0);
                let [x, y] = placed.anchor([h as i16, v as i16]);
                self.alignment_point = Vector3::new(x, y, self.insertion_point.z);
                return;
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
                            crate::entities::mtext::set_width(m, v);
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
        line: attribute_line(a),
        text_style: &a.text_style,
        layer: &a.common.layer,
        normal: a.normal,
        mtext_flag: a.mtext_flag,
        rectangle_width: a.embedded_mtext.as_ref().map_or(0.0, |m| m.rectangle_width),
        extents: a.embedded_mtext.as_ref().map_or([0.0; 2], |m| [m.extents_width, m.extents_height]),
        embedded: embedded_anchor(a),
    }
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
        Some(build_attr_render(attr_inputs(self), document))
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
    use crate::entities::single_line::SingleLine;

    /// The run of a one-line attribute: where it starts and ends along x, and
    /// whether its letters stand up.
    fn run(attribute: &AttributeEntity) -> (f64, f64, bool) {
        let document = document::Document::new();
        let rendered = attribute.to_render(&document).expect("attribute render");
        let RenderObject::Text(strokes) = rendered.object else {
            panic!("attribute must render as text");
        };
        let run = strokes[0].run().expect("glyph run");
        let advance = SingleLine::new("ABC", &run.font, run.height, 1.0).advance;
        let (start, cos) = (strokes[0].origin[0], run.rotation.cos() as f64);
        assert!(run.rotation.sin().abs() < 1.0e-5);
        (start, start + (advance * run.width_factor) as f64 * cos, cos > 0.0)
    }

    /// Group 71 = 4 mirrors an attribute over its baseline, 2 along it, and
    /// neither moves it off its alignment point.
    #[test]
    fn upside_down_and_backward_attributes_stay_on_their_point() {
        let near = |a: f64, b: f64| (a - b).abs() < 0.2;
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

            // These two go by the ink, a little inside the pen's way.
            a.horizontal_alignment = AHA::Center;
            let (start, end, _) = run(&a);
            assert!((start + end - 20.0).abs() < 0.2 * width, "{flags}: {start}..{end}");

            a.horizontal_alignment = AHA::Right;
            let (_, end, _) = run(&a);
            assert!((end - 10.0).abs() < 0.2 * width, "{flags}: ..{end}");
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
            .filter(|s| s.run().is_some())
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

    /// Every point drawn, in the drawing's plane.
    fn points(a: &AttributeEntity, document: &document::Document) -> Vec<[f64; 2]> {
        let RenderObject::Text(strokes) = a.to_render(document).expect("text").object else {
            panic!("an attribute renders as text")
        };
        let placed = |s: &TextStroke| {
            let at = s.origin;
            let (strokes, fill_tris) = s.outlines();
            let points = strokes.iter().flatten().chain(&fill_tris);
            points
                .map(|&[x, y]| [at[0] + f64::from(x), at[1] + f64::from(y)])
                .collect::<Vec<_>>()
        };
        strokes.iter().flat_map(placed).collect()
    }

    fn same(got: &[[f64; 2]], want: &[[f64; 2]]) -> bool {
        let near = |(a, b): (&[f64; 2], &[f64; 2])| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-4;
        !got.is_empty() && got.len() == want.len() && got.iter().zip(want).all(near)
    }

    /// A backward and upside down style turns a text of one line, never a
    /// paragraph; the attribute's own backward flag mirrors one end for end.
    #[test]
    fn only_its_own_backward_flag_mirrors_a_multiline_attribute() {
        let plain = document::Document::new();
        let mut turned = document::Document::new();
        let style = turned.text_styles.get_mut("Standard").expect("Standard");
        (style.flags.backward, style.flags.upside_down) = (true, true);

        let mut a = top_left(Vector3::new(3.0, 1.0, 0.0));
        let read = points(&a, &plain);
        assert!(same(&points(&a, &turned), &read), "the style turned it");
        a.text_generation_flags = 4;
        assert!(same(&points(&a, &plain), &read), "upside down turned it");
        a.text_generation_flags = 2;
        let mirrored: Vec<_> = read.iter().map(|&[x, y]| [6.0 - x, y]).collect();
        assert!(same(&points(&a, &turned), &mirrored), "not mirrored about its point");
    }

    /// The background of a field in it covers the letters where they are.
    #[test]
    fn the_cells_of_a_backward_multiline_attribute_lie_on_its_letters() {
        let document = document::Document::new();
        let mut a = top_left(Vector3::new(3.0, 1.0, 0.0));
        for flags in [0, 2] {
            a.text_generation_flags = flags;
            let (cells, at, _) = attribute_cells(&a, &document).expect("cells");
            let ends = |xs: &mut dyn Iterator<Item = f64>| {
                xs.fold([f64::MAX, f64::MIN], |[a, b], x| [a.min(x), b.max(x)])
            };
            let [left, right] = ends(&mut points(&a, &document).iter().map(|p| p[0] - at[0]));
            let [from, to] = ends(&mut cells.iter().flat_map(|c| [c.local[0], c.local[2]].map(f64::from)));
            assert!((left - from).abs() < H && (right - to).abs() < H, "{flags}: {from} {to}, not {left} {right}");
        }
    }

    /// A line feed in a value of one line, with a carriage return or without,
    /// starts a line of its own; between two points the lines keep one size,
    /// which brings the longest to the second point.
    #[test]
    fn a_single_line_value_with_line_feeds() {
        let document = document::Document::new();
        let mut a = AttributeEntity::new("NOTA".into(), "AL\r\nCODE\nB".into());
        a.height = H;
        a.alignment_point = Vector3::new(30.0, 0.0, 0.0);
        for alignment in [AHA::Left, AHA::Aligned, AHA::Fit] {
            a.horizontal_alignment = alignment;
            let RenderObject::Text(strokes) = a.to_render(&document).expect("text").object else {
                panic!("an attribute renders as text")
            };
            let runs: Vec<_> = strokes.iter().filter_map(|s| s.run()).collect();
            assert!(runs.iter().map(|run| run.text.as_str()).eq(["AL", "CODE", "B"]));
            let size = |i: usize| [runs[i].height, runs[i].width_factor];
            assert!(size(0) == size(1) && size(1) == size(2), "{alignment:?}");
            let right = points(&a, &document).iter().map(|p| p[0]).fold(f64::MIN, f64::max);
            assert!(alignment == AHA::Left || (right - 30.0).abs() < 1.0, "{alignment:?}: {right}");
        }
    }

    /// `\P` breaks the line of a paragraph only.
    #[test]
    fn a_single_line_attribute_shows_its_backslash_codes() {
        let document = document::Document::new();
        let mut a = AttributeEntity::new("NOTA".into(), r"ROW ONE\PROW TWO".into());
        a.height = H;
        let RenderObject::Text(strokes) = a.to_render(&document).expect("text").object else {
            panic!("an attribute renders as text")
        };
        let shown: Vec<_> = strokes
            .iter()
            .filter_map(|s| s.run())
            .map(|run| crate::display::wire_model::clean_searchable_text(&run.text))
            .collect();
        assert_eq!(shown, [r"ROW ONE\PROW TWO"]);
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
            .filter_map(|s| s.run().map(|r| (r.text.clone(), s.color)))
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
