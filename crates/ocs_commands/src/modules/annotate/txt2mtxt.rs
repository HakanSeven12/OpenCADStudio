//! TXT2MTXT (Combine Text): TEXT and MTEXT objects merged into one MTEXT, or
//! each TEXT (and each line of an MTEXT) turned into an MTEXT of its own.
//!
//! The combined MTEXT sits at the top-left corner of the first object (the
//! topmost one unless the selection order is kept) and takes its layer, style,
//! height and rotation. With word-wrap the objects run on separated by spaces
//! in a box as wide as their bounding box (plus half a percent), and an even
//! pitch between them becomes the line spacing factor. Without it each object
//! starts a paragraph; unless line spacing is forced uniform, each paragraph
//! keeps its own pitch (`\pxsm` / `\psm`). A height change starts `\H<h>;`.

use document::entities::{
    AttachmentPoint, DrawingDirection, LineSpacingStyle, MText, TextHorizontalAlignment as HA,
};
use document::types::Vector3;
use document::{Document, EntityType, Handle};

use crate::entities::mtext_plane::{leveled, stand_up};
use crate::entities::multileader_plane::dvec;
use crate::entities::text_support::{
    mtext_visible_text, resolve_dxf_special_chars, text_local_bounds,
};
use crate::entities::transform::WorkingPlane;
use ocs_model::text::lff::Deco;
use ocs_model::text::signs::{Sign, Signs};

/// What the command does to the drawing.
pub struct Txt2MtxtPlan {
    pub erase: Vec<Handle>,
    pub add: Vec<EntityType>,
}

/// One TEXT or MTEXT of the selection, in its own frame. The frame of one that does
/// not lie level is in its object coordinates.
struct Piece<'a> {
    handle: Handle,
    entity: &'a EntityType,
    /// MTEXT-encoded value.
    content: String,
    height: f64,
    /// The frame's origin and direction.
    origin: [f64; 2],
    rotation: f64,
    /// Box in the frame: left, right, last baseline, top.
    rect: [f64; 4],
    first_baseline: f64,
}

impl Piece<'_> {
    fn point(&self, x: f64, y: f64) -> [f64; 2] {
        let (s, c) = self.rotation.sin_cos();
        [
            self.origin[0] + x * c - y * s,
            self.origin[1] + x * s + y * c,
        ]
    }

    fn top_left(&self) -> [f64; 2] {
        self.point(self.rect[0], self.rect[3])
    }

    fn corners(&self) -> [[f64; 2]; 4] {
        let [l, r, b, t] = self.rect;
        [
            self.point(l, b),
            self.point(r, b),
            self.point(r, t),
            self.point(l, t),
        ]
    }

    /// First and last baselines, as heights in a frame turned by `angle`.
    fn baselines(&self, angle: f64) -> (f64, f64) {
        let [l, _, b, _] = self.rect;
        (
            up(self.point(l, self.first_baseline), angle),
            up(self.point(l, b), angle),
        )
    }
}

/// Height of a WCS point in a frame turned by `angle`.
fn up(p: [f64; 2], angle: f64) -> f64 {
    let (s, c) = angle.sin_cos();
    -p[0] * s + p[1] * c
}

/// A TEXT value as MTEXT content: the lines along it (`%%u`, `%%o`, `%%k`) become
/// the switches of an MTEXT, and its other `%%` codes what they draw. A backslash
/// is dropped unless it starts a `\U+` / `\M+` character code.
fn text_content(value: &str) -> String {
    let signs: Vec<Sign> = Signs(value).collect();
    let mut on = [false; 3];
    let mut out = String::new();
    for (i, sign) in signs.iter().enumerate() {
        match *sign {
            Sign::Line(line) => {
                let on = &mut on[line as usize];
                *on = !*on;
                let (starts, ends) = match line {
                    Deco::Under => ("\\L", "\\l"),
                    Deco::Over => ("\\O", "\\o"),
                    Deco::Strike => ("\\K", "\\k"),
                };
                out.push_str(if *on { starts } else { ends });
            }
            Sign::Char('\\') => {
                let is = |at: usize, chars: &str| {
                    matches!(signs.get(at), Some(Sign::Char(ch)) if chars.contains(*ch))
                };
                if is(i + 1, "UM") && is(i + 2, "+") {
                    out.push('\\');
                }
            }
            Sign::Char(ch) => push_literal(&mut out, ch),
        }
    }
    out
}

/// Writes `ch` so that an MTEXT draws it.
fn push_literal(out: &mut String, ch: char) {
    match ch {
        '\\' | '{' | '}' => out.extend(['\\', ch]),
        '\u{A0}' => out.push_str("\\~"),
        '\t' => out.push_str("^I"),
        // A sign drawn by its code has the shape the font keeps for it, and
        // two percent signs of the text start none.
        '∅' => out.push_str("%%c"),
        '%' if out.ends_with('%') => out.push_str("\\U+0025"),
        _ => out.push(ch),
    }
}

fn piece<'a>(handle: Handle, entity: &'a EntityType, doc: &Document) -> Option<Piece<'a>> {
    match entity {
        EntityType::Text(t) => {
            let p = crate::entities::text::text_run_placement_at_scale(t, doc, 1.0);
            // The text runs to its last inked stroke, not to the pen's end
            // (measured: "Second line" in txt at 2.5 spans 23.75, the
            // advance less the last glyph's gap).
            let right = text_local_bounds(
                &p.font,
                &resolve_dxf_special_chars(&t.value),
                p.height,
                p.width_factor,
                p.oblique,
            )
            .map_or(0.0, |b| b.ink_max[0] as f64);
            Some(Piece {
                handle,
                entity,
                content: text_content(&t.value),
                height: p.height as f64,
                origin: p.origin,
                rotation: p.rotation as f64,
                rect: [0.0, right, 0.0, p.height as f64],
                first_baseline: 0.0,
            })
        }
        EntityType::MText(m) => {
            let level = leveled(m);
            let m = level.as_ref().map_or(&**m, |(level, _)| level);
            let layout = crate::entities::mtext::layout_of(m, doc, false);
            let [left, _, right, top] = layout.block.map(f64::from);
            let baselines = layout.line_baselines.iter().map(|y| f64::from(*y));
            Some(Piece {
                handle,
                entity,
                content: m.value.clone(),
                height: m.height,
                origin: [m.insertion_point.x, m.insertion_point.y],
                rotation: m.rotation,
                first_baseline: f64::from(layout.v_offset),
                rect: [left, right, baselines.fold(top, f64::min), top],
            })
        }
        _ => None,
    }
}

/// A new MTEXT with `source`'s layer, colour and style, at a place in its frame.
fn mtext_from(
    source: &EntityType,
    value: String,
    at: [f64; 2],
    height: f64,
    rotation: f64,
) -> MText {
    let mut m = MText::new();
    let (common, style, z) = match source {
        EntityType::Text(t) => (&t.common, &t.style, t.insertion_point.z),
        EntityType::MText(t) => {
            let level = leveled(t);
            let z = level.map_or(t.insertion_point.z, |(level, _)| level.insertion_point.z);
            (&t.common, &t.style, z)
        }
        _ => unreachable!("pieces are TEXT or MTEXT"),
    };
    m.common = common.clone();
    m.common.handle = Handle::NULL;
    m.common.reactors.clear();
    m.common.xdictionary_handle = None;
    m.style = style.clone();
    m.value = value;
    m.insertion_point = Vector3::new(at[0], at[1], z);
    m.height = height;
    m.rotation = rotation;
    crate::entities::mtext::set_width(&mut m, 0.0);
    m.attachment_point = AttachmentPoint::TopLeft;
    m.drawing_direction = DrawingDirection::ByStyle;
    m.line_spacing_style = LineSpacingStyle::AtLeast;
    m.line_spacing_factor = 1.0;
    m
}

/// `m`, laid out in the frame of `source`, in the drawing.
fn placed(mut m: MText, source: &EntityType) -> EntityType {
    let normal = match source {
        EntityType::Text(t) => t.normal,
        EntityType::MText(t) => t.normal,
        _ => unreachable!("pieces are TEXT or MTEXT"),
    };
    let plane = WorkingPlane::of_normal(dvec(normal));
    if !plane.is_identity() {
        stand_up(&mut m, plane);
    }
    EntityType::MText(Box::new(m))
}

/// Each TEXT and each line of an MTEXT as an MTEXT of its own. A TEXT keeps
/// its horizontal justification as a top attachment.
fn separate(p: &Piece, doc: &Document) -> Vec<EntityType> {
    match p.entity {
        EntityType::Text(t) => {
            let (x, attachment) = match t.horizontal_alignment {
                HA::Center | HA::Middle => (0.5, AttachmentPoint::TopCenter),
                HA::Right => (1.0, AttachmentPoint::TopRight),
                _ => (0.0, AttachmentPoint::TopLeft),
            };
            let at = p.point(p.rect[0] + x * (p.rect[1] - p.rect[0]), p.rect[3]);
            let mut m = mtext_from(p.entity, p.content.clone(), at, p.height, p.rotation);
            m.attachment_point = attachment;
            vec![placed(m, p.entity)]
        }
        EntityType::MText(m) => {
            // ponytail: a line keeps only its text, not inline formatting.
            let layout = crate::entities::mtext::layout_of(m, doc, false);
            let shown: Vec<char> = mtext_visible_text(&m.value).chars().collect();
            let line = |(i, chars): (usize, &std::ops::Range<usize>)| {
                let text: String = shown.get(chars.clone())?.iter().collect();
                let text = text.trim_end();
                if text.trim().is_empty() {
                    return None;
                }
                let mut value = String::with_capacity(text.len());
                text.chars().for_each(|ch| push_literal(&mut value, ch));
                let height = f64::from(layout.line_caps[i]);
                let mut line = mtext_from(p.entity, value, p.origin, height, p.rotation);
                // It hangs from the top of its letters.
                let own = crate::entities::mtext::layout_of(&line, doc, false);
                let up = layout.line_baselines[i] - own.v_offset;
                let [x, y] = p.point(f64::from(layout.line_starts[i]), f64::from(up));
                (line.insertion_point.x, line.insertion_point.y) = (x, y);
                Some(placed(line, p.entity))
            };
            layout.line_chars.iter().enumerate().filter_map(line).collect()
        }
        _ => Vec::new(),
    }
}

/// The edit for `selected` (in selection order); `None` when nothing in it is
/// text.
pub fn plan(
    selected: &[(Handle, &EntityType)],
    doc: &Document,
    settings: Txt2MtxtSettings,
) -> Option<Txt2MtxtPlan> {
    let mut pieces: Vec<Piece> = selected
        .iter()
        .filter_map(|(h, e)| piece(*h, e, doc))
        .collect();
    let frame = pieces.first()?.rotation;
    if !settings.combine {
        return Some(Txt2MtxtPlan {
            erase: pieces.iter().map(|p| p.handle).collect(),
            add: pieces.iter().flat_map(|p| separate(p, doc)).collect(),
        });
    }
    if !settings.select_order {
        // Top-down; a tie keeps the selection order.
        let top = |p: &Piece| {
            p.corners()
                .map(|c| up(c, frame))
                .into_iter()
                .fold(f64::MIN, f64::max)
        };
        pieces.sort_by(|a, b| top(b).total_cmp(&top(a)));
    }
    let first = &pieces[0];
    let frame = first.rotation;
    // Each paragraph's pitch to the next one, as a factor of the default
    // step (5/3 of its text height).
    let pitches: Vec<f64> = pieces
        .windows(2)
        .map(|w| {
            let gap = w[0].baselines(frame).1 - w[1].baselines(frame).0;
            (gap / (w[0].height * 5.0 / 3.0)).clamp(0.25, 4.0)
        })
        .collect();
    let per_paragraph = !settings.word_wrap && !settings.uniform_spacing;
    let mut value = String::new();
    let mut current = first.height;
    for (i, p) in pieces.iter().enumerate() {
        if i > 0 {
            value.push_str(if settings.word_wrap { " " } else { "\\P" });
        }
        if let (true, Some(pitch)) = (per_paragraph, pitches.get(i)) {
            let x = if i == 0 { "x" } else { "" };
            value.push_str(&format!("\\p{x}sm{pitch:.2};"));
        }
        if (p.height - current).abs() > 1e-9 {
            value.push_str(&format!("\\H{:.4};", p.height));
            current = p.height;
        }
        value.push_str(&p.content);
    }
    let mut m = mtext_from(first.entity, value, first.top_left(), first.height, frame);
    if settings.word_wrap {
        // The objects' WCS bounding box, measured along the first one.
        let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for c in pieces.iter().flat_map(|p| p.corners()) {
            bounds = [
                bounds[0].min(c[0]),
                bounds[1].min(c[1]),
                bounds[2].max(c[0]),
                bounds[3].max(c[1]),
            ];
        }
        let (s, c) = frame.sin_cos();
        let along = [
            [bounds[0], bounds[1]],
            [bounds[2], bounds[1]],
            [bounds[2], bounds[3]],
            [bounds[0], bounds[3]],
        ]
        .map(|p| p[0] * c + p[1] * s);
        let span = along.iter().fold(f64::MIN, |a, v| a.max(*v))
            - along.iter().fold(f64::MAX, |a, v| a.min(*v));
        m.rectangle_width = span * 1.005;
        // An even pitch carries over; an uneven one falls back to single.
        if let Some(&pitch) = pitches.first() {
            if pitches.iter().all(|p| (p - pitch).abs() < 1e-4) {
                m.line_spacing_factor = pitch;
            }
        }
    }
    Some(Txt2MtxtPlan {
        erase: pieces.iter().map(|p| p.handle).collect(),
        add: vec![placed(m, first.entity)],
    })
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["TXT2MTXT"]
});

/// TXT2MTXT (Combine Text) settings, the profile values
/// TXT2MTXTCOMBINEMTEXT, TXT2MTXTTEXTORDER, TXT2MTXTWORDWRAP and
/// TXT2MTXTLINESPACING.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Txt2MtxtSettings {
    /// Combine everything into one MTEXT (else each TEXT becomes its own).
    pub combine: bool,
    /// Keep the selection order (else sort top-down).
    pub select_order: bool,
    /// Run the lines on separated by spaces in a computed width (else one
    /// paragraph per object).
    pub word_wrap: bool,
    /// Force uniform line spacing (always on while word-wrap is).
    pub uniform_spacing: bool,
}

impl Default for Txt2MtxtSettings {
    fn default() -> Self {
        Self {
            combine: true,
            select_order: false,
            word_wrap: true,
            uniform_spacing: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::mtext::layout_of;

    /// What the command makes of `value`, line by line, and the text it came from.
    fn lines(value: &str, rotation: f64) -> (Document, MText, Vec<MText>) {
        let document = Document::new();
        let mut text = MText::with_value(value, Vector3::new(100.0, 50.0, 0.0));
        text.height = 2.0;
        text.rotation = rotation;
        text.attachment_point = AttachmentPoint::MiddleCenter;
        crate::entities::mtext::set_width(&mut text, 0.0);
        let entity = EntityType::MText(Box::new(text.clone()));
        let settings = Txt2MtxtSettings { combine: false, ..Default::default() };
        let plan = plan(&[(Handle::NULL, &entity)], &document, settings).expect("a plan");
        let added = plan.add.into_iter().map(|entity| match entity {
            EntityType::MText(line) => *line,
            other => panic!("{other:?}"),
        });
        (document, text, added.collect())
    }

    /// Where the lines of `text` start, in the drawing.
    fn starts(text: &MText, document: &Document) -> Vec<[f64; 2]> {
        let layout = layout_of(text, document, false);
        let (sin, cos) = text.rotation.sin_cos();
        let at = layout.line_starts.iter().zip(&layout.line_baselines);
        at.map(|(x, y)| (f64::from(*x), f64::from(*y)))
            .map(|(x, y)| {
                let from = text.insertion_point;
                [from.x + x * cos - y * sin, from.y + x * sin + y * cos]
            })
            .collect()
    }

    /// Letters of several scripts, borrowed ones and changes of format leave no
    /// blanks in a word, and each line stays where it was drawn, whatever the
    /// height of the others.
    #[test]
    fn a_line_of_a_paragraph_is_a_text_of_its_own() {
        for rotation in [0.0, std::f64::consts::FRAC_PI_2] {
            let value = "кв.м  120m²{\\C1;x}y\\~z\\P\\P{\\H3x;A{B}}\\P\\{C\\}\\\\D";
            let (document, text, lines) = lines(value, rotation);
            let values: Vec<&str> = lines.iter().map(|line| line.value.as_str()).collect();
            assert_eq!(values, ["кв.м  120m²xy\\~z", "AB", "\\{C\\}\\\\D"]);
            assert!(lines.iter().map(|line| line.height).eq([2.0, 6.0, 2.0]));
            let mut was = starts(&text, &document);
            was.remove(1);
            for (line, was) in lines.iter().zip(was) {
                let [now] = starts(line, &document)[..] else {
                    panic!("one line");
                };
                let off = (now[0] - was[0]).hypot(now[1] - was[1]);
                assert!(off < 1e-3, "{:?} went from {was:?} to {now:?}", line.value);
            }
        }
    }

    /// The texts of an elevation make paragraphs of it, as they do on the level.
    #[test]
    fn the_texts_of_an_elevation_stay_in_it() {
        use crate::entities::mtext_plane::reading_direction;
        let document = Document::new();
        let plane = WorkingPlane::new(dvec(Vector3::new(3.0, 4.0, 5.0)), glam::DVec3::X, glam::DVec3::Z);
        let mut lines = MText::with_value("AB\\PCD", Vector3::new(10.0, 5.0, 0.0));
        lines.height = 2.0;
        let mut line = document::entities::Text::with_value("EF", Vector3::new(10.0, 20.0, 0.0));
        line.height = 2.0;
        let level = [EntityType::MText(Box::new(lines)), EntityType::Text(Box::new(line))];
        for combine in [false, true] {
            let made = |texts: &[EntityType]| {
                let selected: Vec<_> = texts.iter().map(|text| (Handle::NULL, text)).collect();
                let settings = Txt2MtxtSettings { combine, ..Default::default() };
                plan(&selected, &document, settings).expect("a plan").add
            };
            let stood: Vec<_> = level.iter().map(|text| plane.place_entity(text.clone())).collect();
            let (got, want) = (made(&stood), made(&level));
            assert_eq!((got.len(), want.len()), if combine { (1, 1) } else { (3, 3) });
            for (got, want) in got.into_iter().zip(want) {
                let (EntityType::MText(got), EntityType::MText(want)) = (got, plane.place_entity(want))
                else {
                    panic!("paragraphs")
                };
                assert_eq!(got.value, want.value);
                let off = (got.insertion_point - want.insertion_point).length();
                assert!(off < 1e-4, "{:?}, not {:?}", got.insertion_point, want.insertion_point);
                assert!((reading_direction(&got) - reading_direction(&want)).length() < 1e-9);
                assert!((got.normal - want.normal).length() < 1e-9);
            }
        }
    }

    /// What a TEXT draws, an MTEXT of the same content draws too.
    #[test]
    fn a_text_reads_the_same_as_a_paragraph() {
        for (value, content) in [
            ("50%%%", "50%"),
            ("%%%%c", "%\\U+0025c"),
            ("%%uA%%u%%oB%%kC", "\\LA\\l\\OB\\KC"),
            ("%%uA%%u %%oB%%o %%kC%%K", "\\LA\\l \\OB\\o \\KC\\k"),
            ("%%c20 5%%d %%065", "%%c20 5° A"),
            ("{A}\\B\\U+00B2", "\\{A\\}B\\U+00B2"),
        ] {
            assert_eq!(text_content(value), content, "{value}");
        }
    }
}
