//! Text after a mirror: with MIRRTEXT off it is still one to read, in the box
//! the mirror left it in; with MIRRTEXT on it is the mirror image of what it was.

use std::f64::consts::{PI, TAU};

use document::entities::{AttachmentPoint, MText};
use document::types::Vector3;
use document::{Document, EntityType};

use super::{turns_back, EntityTransform};
use crate::entities::attribute::{attribute_line, definition_line};
use crate::entities::mtext_plane::{on_the_level, reading_angle};
use crate::entities::single_line::{turned_over, LineSpec};
use crate::entities::text::text_line;

/// What a mirror needs to keep a text-like entity readable when MIRRTEXT
/// (`header.mirror_text`) is off: the angles it is stored with and, for a line
/// of text, how it lies.
#[derive(Clone)]
pub struct TextOrient {
    rotation: f64,
    oblique: f64,
    line: Option<LineInk>,
}

/// A line of text seen from its pen's start, along its baseline and up from it.
#[derive(Clone)]
struct LineInk {
    /// The angle it reads at.
    direction: f64,
    /// Its height, which the block it is taken out of may change.
    height: f64,
    /// Left end and right end of its ink added up, and bottom and top.
    ends: [f64; 2],
    /// The point its justification (groups 72 and 73) goes by.
    anchor: [f64; 2],
    justification: [i16; 2],
}

impl LineInk {
    fn of(line: LineSpec, style: &str, document: &Document) -> Self {
        let style = crate::entities::text_support::resolve_text_style(style, document);
        let placed = line.place(&style, 1.0).line;
        // A backward text runs the other way from its start, and one that is
        // upside down hangs from it.
        let (backward, upside_down) = turned_over(&style, line.flags);
        let seen = |[x, y]: [f32; 2]| {
            let side = |turned: bool, v: f32| f64::from(if turned { -v } else { v });
            [side(backward, x), side(upside_down, y)]
        };
        let [left, bottom, right, top] = placed.ink;
        Self {
            direction: line.direction(&style),
            height: line.height,
            ends: seen([left + right, bottom + top]),
            anchor: seen(placed.anchor(line.justification)),
            justification: line.justification,
        }
    }
}

/// Snapshot the orientation of a text, attribute, mtext or leader with a text,
/// or `None` for any other kind. Shapes are not text: MIRRTEXT leaves them
/// mirrored.
pub fn capture_text_orient(e: &EntityType, document: &Document) -> Option<TextOrient> {
    let ink = |line, style: &str| Some(LineInk::of(line, style, document));
    let (rotation, oblique, line) = match e {
        EntityType::Text(t) => (t.rotation, t.oblique_angle, ink(text_line(t), &t.style)),
        // A definition shows its tag.
        EntityType::AttributeDefinition(a) => {
            (a.rotation, a.oblique_angle, ink(definition_line(a), &a.text_style))
        }
        EntityType::AttributeEntity(a) => {
            let line = a.embedded_mtext.is_none().then(|| ink(attribute_line(a), &a.text_style));
            (a.rotation, a.oblique_angle, line.flatten())
        }
        EntityType::MText(m) => (reading_angle(m), 0.0, None),
        EntityType::Leader(l) if !l.annotation_handle.is_null() => {
            let along = l.horizontal_direction;
            (along.y.atan2(along.x), 0.0, None)
        }
        _ => return None,
    };
    Some(TextOrient { rotation, oblique, line })
}

/// Make a mirrored line of text readable in the box the mirror left its ink in:
/// `rotation` is the reflected angle, `insertion` / `alignment` the reflected
/// points, `height` that of the text now. The text turns half a turn against the
/// reflected baseline, its ends changing places, or keeps it and moves across it
/// to the other side.
fn readable_line(
    rotation: &mut f64,
    insertion: &mut Vector3,
    alignment: &mut Vector3,
    height: f64,
    was: &TextOrient,
) {
    let Some(line) = &was.line else {
        return;
    };
    let reflected = *rotation + was.rotation - line.direction;
    let turns = turns_back(reflected, line.direction);
    *rotation = if turns { (reflected + PI).rem_euclid(TAU) } else { reflected };
    let [horizontal, vertical] = line.justification;
    let two_points = matches!(horizontal, 3 | 5);
    if two_points && turns {
        std::mem::swap(insertion, alignment);
        return;
    }
    let size = if line.height > 0.0 { height / line.height } else { 1.0 };
    let [x, y] = line.anchor.map(|v| v * size);
    let ends = line.ends.map(|v| v * size);
    // How far the point it hangs from moves along the text and up from it
    // (measured, also that Right goes by its pen's start).
    let step = match (horizontal, turns) {
        (4, _) => [0.0, 0.0],
        (2, true) if vertical == 0 => [x, 0.0],
        (_, true) => [2.0 * x - ends[0], 0.0],
        (_, false) => [0.0, 2.0 * y - ends[1]],
    };
    let (sin, cos) = rotation.sin_cos();
    let moved = |p: Vector3, [along, up]: [f64; 2]| {
        Vector3::new(p.x + along * cos - up * sin, p.y + along * sin + up * cos, p.z)
    };
    if line.justification == [0, 0] {
        *insertion = moved(*insertion, step);
        return;
    }
    *alignment = moved(*alignment, step);
    *insertion = if two_points {
        moved(*insertion, step)
    } else {
        Vector3 { z: insertion.z, ..moved(*alignment, [-x, -y]) }
    };
}

/// Make a mirrored paragraph that ran at `was` readable in the box the mirror
/// left it: it turns like a line of text and hangs from the other side.
fn readable_paragraph(m: &mut MText, was: f64) {
    let turns = turns_back(m.rotation, was);
    turn_level_paragraph(m, turns, !turns);
}

/// Read a paragraph from the other end of its lines (`along`), from their other side
/// (`over`) or both, in the box it is in: it hangs from the other side of its point.
pub fn turn_paragraph(m: &mut MText, along: bool, over: bool) {
    on_the_level(m, |m| turn_level_paragraph(m, along, over));
}

fn turn_level_paragraph(m: &mut MText, along: bool, over: bool) {
    m.dwg_x_direction = None;
    if along {
        m.rotation = (m.rotation + PI).rem_euclid(TAU);
    }
    // The nine points go row by row, from the left and from the top.
    let point = m.attachment_point as i16 - 1;
    let other = |place: i16, turns: bool| if turns { 2 - place } else { place };
    let (row, column) = (other(point / 3, over), other(point % 3, along));
    m.attachment_point = AttachmentPoint::from(3 * row + column + 1);
}

/// Restores readable text orientation after a mirror (MIRRTEXT off).
pub fn restore_text_orient(e: &mut EntityType, o: &TextOrient, t: &EntityTransform) {
    let flat = matches!(t, EntityTransform::Mirror { working_normal, .. }
        if working_normal.normalize_or(glam::DVec3::Z).abs_diff_eq(glam::DVec3::Z, 1e-10));
    make_readable(e, o, flat);
}

/// The same for what any transform mirrored, in the plan of the drawing when
/// `flat`: a text that stands otherwise only gets its angle back.
pub fn make_readable(e: &mut EntityType, o: &TextOrient, flat: bool) {
    let in_plane = |normal: &Vector3| flat && faces_up(normal);
    match e {
        EntityType::Text(t) => {
            t.oblique_angle = o.oblique;
            if !in_plane(&t.normal) {
                t.rotation = o.rotation;
                return;
            }
            let mut alignment = t.alignment_point.unwrap_or(t.insertion_point);
            readable_line(&mut t.rotation, &mut t.insertion_point, &mut alignment, t.height, o);
            if t.alignment_point.is_some() {
                t.alignment_point = Some(alignment);
            }
        }
        EntityType::AttributeDefinition(a) => {
            a.oblique_angle = o.oblique;
            if !in_plane(&a.normal) {
                a.rotation = o.rotation;
                return;
            }
            if let Some(m) = a.embedded_mtext.as_mut() {
                readable_paragraph(m, o.rotation);
            }
            let height = a.height;
            readable_line(&mut a.rotation, &mut a.insertion_point, &mut a.alignment_point, height, o);
        }
        EntityType::AttributeEntity(a) => {
            a.oblique_angle = o.oblique;
            if !in_plane(&a.normal) {
                a.rotation = o.rotation;
                return;
            }
            match a.embedded_mtext.as_mut() {
                // The paragraph is what a multi-line attribute shows.
                Some(m) => {
                    readable_paragraph(m, o.rotation);
                    a.rotation = m.rotation;
                }
                None => {
                    let height = a.height;
                    readable_line(&mut a.rotation, &mut a.insertion_point, &mut a.alignment_point, height, o)
                }
            }
        }
        // It is read in its own plane, wherever the mirror took that (measured).
        EntityType::MText(m) => on_the_level(m, |m| readable_paragraph(m, o.rotation)),
        // A leader runs the way its text now reads.
        EntityType::Leader(l) => {
            let along = l.horizontal_direction;
            if turns_back(along.y.atan2(along.x), o.rotation) {
                l.horizontal_direction = Vector3::new(-along.x, -along.y, -along.z);
            }
        }
        _ => {}
    }
}

/// Whether a text with this normal is read from above, in the plan of the
/// drawing.
pub fn faces_up(normal: &Vector3) -> bool {
    normal.x.abs() < 1e-9 && normal.y.abs() < 1e-9 && normal.z > 0.0
}

/// MIRRTEXT on: a real MIRROR makes text a true glyph mirror. `apply_transform`
/// already reflects the baseline rotation to `2·axis − rot`; the reflected glyph
/// frame is that rotation plus 180° with the backward bit (`0x2`) toggled, which
/// is what the format holds (upside-down `0x4` untouched). Toggling — not setting —
/// keeps a double mirror an involution. Only single-line TEXT carries group 71; an
/// MTEXT turns its normal round instead (measured). A Shape keeps the reflected
/// rotation (readable-but-rotated), which is standard-conforming.
/// The backward glyphs are the mirror image, slant included, so the oblique
/// angle the reflected baseline negated comes back.
pub fn mirror_true_text_flags(e: &mut EntityType) {
    let (flags, rotation, oblique) = match e {
        EntityType::Text(t) => (
            &mut t.generation_flags,
            &mut t.rotation,
            &mut t.oblique_angle,
        ),
        EntityType::AttributeDefinition(a) => (
            &mut a.text_generation_flags,
            &mut a.rotation,
            &mut a.oblique_angle,
        ),
        EntityType::AttributeEntity(a) => (
            &mut a.text_generation_flags,
            &mut a.rotation,
            &mut a.oblique_angle,
        ),
        EntityType::MText(m) => return m.normal = -m.normal,
        _ => return,
    };
    *flags ^= 0x2;
    *rotation = (*rotation + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU);
    *oblique = -*oblique;
}
