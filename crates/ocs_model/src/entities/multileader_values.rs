//! The values a multileader shows in the attributes of its block, such as the
//! number of a balloon.
//!
//! With MIRRTEXT off they can be read however the block is turned or mirrored: the
//! right way up along the direction the multileader keeps for its plane, which turns
//! with it, and in the box the block gives them. With MIRRTEXT on they are part of
//! the block, and a mirrored one shows them mirrored. Their letters are those of their
//! text style (measured).

use std::f64::consts::{PI, TAU};

use document::entities::attribute_definition::HorizontalAlignment as Side;
use document::entities::attribute_definition::VerticalAlignment as Row;
use document::entities::{AttributeDefinition, AttributeEntity, Entity, Insert, MultiLeader};
use document::types::Vector3;
use document::Document;

use crate::entities::attribute::{attribute_line, attribute_text_start_in, insertion_is_derived};
use crate::entities::block_ref::insert_transform;
use crate::entities::multileader::{block_content_definitions, stored_block_attribute};
use crate::entities::multileader_plane::{coordinates_of, dvec};
use crate::entities::text_support::{resolve_text_style, ResolvedTextStyle};
use crate::entities::transform::{mirror_letters, reads_upright, turn_paragraph};

/// The attributes `insert`, the block of `ml`, is drawn with.
pub fn shown_values(
    document: &Document,
    ml: &MultiLeader,
    insert: &Insert,
) -> Vec<AttributeEntity> {
    let readable = !document.header.mirror_text;
    let level = angle_of_its_plane(ml);
    let mirrored = insert.x_scale() * insert.y_scale() < 0.0;
    let transform = insert_transform(document, insert);
    let show = |(index, definition): (usize, &AttributeDefinition)| {
        let value = stored_block_attribute(ml, definition.common.handle, index);
        let value = value.map(|stored| stored.text.clone());
        let mut shown = AttributeEntity::from_definition(definition, value);
        take_the_letters_of_its_style(&mut shown, document);
        let style = resolve_text_style(&shown.text_style, document);
        // One that stands on its head in the block turns round its point there.
        let hangs = shown.embedded_mtext.is_none() && !attribute_line(&shown).has_two_points();
        if readable && hangs && !reads_upright(shown.rotation) {
            shown.rotation = half_turn(shown.rotation);
        }
        start_at_its_value(&mut shown, &style);
        shown.apply_transform(&transform);
        if readable {
            let along = !reads_upright(shown.rotation - level);
            turn_over(&mut shown, along, along != mirrored, &style);
        } else if mirrored {
            let paragraph = shown.embedded_mtext.as_deref_mut();
            let flags = &mut shown.text_generation_flags;
            mirror_letters(&mut shown.rotation, flags, paragraph);
        }
        shown
    };
    let definitions = block_content_definitions(document, ml);
    definitions.into_iter().enumerate().map(show).collect()
}

/// The angle a multileader is read at, in its object coordinates: that of the direction
/// it keeps for its plane. Without one, or with one that shows the back of the plane, it
/// is read like the drawing.
fn angle_of_its_plane(ml: &MultiLeader) -> f64 {
    let plane = coordinates_of(ml);
    let [along, up] = [ml.context.base_direction, ml.context.base_vertical]
        .map(|way| plane.vector_to_local(dvec(way)));
    if along.cross(up).z > 0.0 {
        along.y.atan2(along.x)
    } else {
        0.0
    }
}

/// The letters are as slanted as those of the style, and as wide unless the definition
/// says another width. It cannot turn them backward or upside down, and its Middle is
/// that of a row of capitals, whatever the value says.
fn take_the_letters_of_its_style(shown: &mut AttributeEntity, document: &Document) {
    if let Some(style) = document.text_styles.get(&shown.text_style) {
        shown.oblique_angle = style.oblique_angle;
        if shown.width_factor == 1.0 {
            shown.width_factor = style.width_factor;
        }
    }
    shown.text_generation_flags = 0;
    if shown.horizontal_alignment == Side::Middle {
        shown.horizontal_alignment = Side::Center;
        shown.vertical_alignment = Row::Middle;
    }
}

fn half_turn(angle: f64) -> f64 {
    (angle + PI).rem_euclid(TAU)
}

/// A justified line stores where its text starts, and that depends on the value.
fn start_at_its_value(shown: &mut AttributeEntity, style: &ResolvedTextStyle) {
    let (side, row) = (shown.horizontal_alignment, shown.vertical_alignment);
    if insertion_is_derived(side, row, shown.is_multiline) {
        shown.insertion_point = attribute_text_start_in(shown, style);
    }
}

/// Read `shown` from its other end (`along`), from the other side of its line (`over`)
/// or both, in the box it is in: it hangs from the other side of its point.
fn turn_over(shown: &mut AttributeEntity, along: bool, over: bool, style: &ResolvedTextStyle) {
    if !along && !over {
        return;
    }
    if let Some(paragraph) = shown.embedded_mtext.as_deref_mut() {
        turn_paragraph(paragraph, along, over);
        shown.rotation = paragraph.rotation;
        return;
    }
    let line = attribute_line(shown);
    if line.has_two_points() {
        turn_between_its_points(shown, along, over, style);
        return;
    }
    if line.justification == [0, 0] {
        shown.alignment_point = shown.insertion_point;
    }
    if along {
        shown.rotation = half_turn(shown.rotation);
        shown.horizontal_alignment = match shown.horizontal_alignment {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            middle => middle,
        };
    }
    if over {
        shown.vertical_alignment = match shown.vertical_alignment {
            Row::Baseline | Row::Bottom => Row::Top,
            Row::Middle => Row::Middle,
            // Half a turn leaves its letters where they were (measured).
            Row::Top if along => Row::Baseline,
            Row::Top => Row::Bottom,
        };
    }
    shown.insertion_point = shown.alignment_point;
    start_at_its_value(shown, style);
}

/// [`turn_over`] for a line that runs from one point to another.
fn turn_between_its_points(
    shown: &mut AttributeEntity,
    along: bool,
    over: bool,
    style: &ResolvedTextStyle,
) {
    if along {
        shown.rotation = half_turn(shown.rotation);
        std::mem::swap(&mut shown.insertion_point, &mut shown.alignment_point);
    }
    if over {
        // Its top comes to where its points were.
        let placed = attribute_line(shown).place(style, 1.0);
        let (sin, cos) = f64::from(placed.rotation).sin_cos();
        let down = Vector3::new(sin, -cos, 0.0) * f64::from(placed.height);
        shown.insertion_point = shown.insertion_point + down;
        shown.alignment_point = shown.alignment_point + down;
    }
}
