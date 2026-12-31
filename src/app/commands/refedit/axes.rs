//! Planar REFEDIT placements with different X and Y scales or a reflection.
//!
//! A text height is measured perpendicular to its baseline. Resolve the
//! two transformed axes in the glyph's own frame, including the shear that
//! appears when the text is oblique to the INSERT axes.
use document::types::{Transform, Vector3};
use document::EntityType;

pub(super) fn unequal_axes(t: &Transform) -> bool {
    needs_planar_transform(t, false)
}

pub(super) fn needs_frame(t: &Transform) -> bool {
    needs_planar_transform(t, true)
}

fn needs_planar_transform(t: &Transform, include_mirror: bool) -> bool {
    let x = t.apply_rotation(Vector3::UNIT_X);
    let y = t.apply_rotation(Vector3::UNIT_Y);
    let size = x.length().max(y.length());
    let tol = size * 1e-10;
    x.z.abs() <= tol
        && y.z.abs() <= tol
        && ((x.length() - y.length()).abs() > tol
            || (x.x * y.x + x.y * y.y).abs() > tol * size
            || (include_mirror && x.x * y.y - x.y * y.x < 0.0))
}

/// The dimension style uses a single scale for height. Match it to the
/// picture's lettering so a later regeneration starts with that height.
pub(super) fn height_scale(t: &Transform, rotation: f64) -> Option<f64> {
    Frame::new(t, rotation).map(|f| f.height)
}

#[derive(Clone, Copy)]
struct Frame {
    along: f64,
    height: f64,
    shear: f64,
    reflected: bool,
    // Length already used by the document's ordinary entity transform.
    default: f64,
}

impl Frame {
    fn new(t: &Transform, rotation: f64) -> Option<Self> {
        let (s, c) = rotation.sin_cos();
        let x = t.apply_rotation(Vector3::new(c, s, 0.0));
        let y = t.apply_rotation(Vector3::new(-s, c, 0.0));
        let along = x.length();
        let det = x.x * y.y - x.y * y.x;
        let default = t.apply_rotation(Vector3::UNIT_X).length();
        if !(det.abs() > 0.0 && along > 0.0 && default > 0.0) {
            return None;
        }
        Some(Self {
            along,
            height: det.abs() / along,
            shear: (x.x * y.x + x.y * y.y) / det.abs(),
            reflected: det < 0.0,
            default,
        })
    }

    // The local vertical of a paragraph facing down or of a flipped
    // single-line text runs the other way along the original normal.
    fn with_reversed_up(mut self, reversed: bool) -> Self {
        if reversed {
            self.shear = -self.shear;
        }
        self
    }

    fn width(self) -> f64 {
        self.along / self.height
    }
    fn oblique(self, angle: f64) -> f64 {
        (self.shear + angle.tan() * self.width()).atan()
    }

    // Use native MTEXT controls for the two attributes that have no
    // separate field. Combine a previous leading adjustment so opening
    // the same instance again cancels it, without nesting formatting.
    fn format(self, value: &mut String) {
        if value.is_empty() {
            return;
        }
        let mut rest = value.as_str();
        let mut width = self.width();
        let mut slant = 0.0;
        if let Some((arg, tail)) = rest.strip_prefix("\\W").and_then(|v| v.split_once(';')) {
            if let Some(w) = arg.strip_suffix('x').and_then(|v| v.parse::<f64>().ok()) {
                width *= w;
                rest = tail;
            }
        }
        if let Some((arg, tail)) = rest.strip_prefix("\\Q").and_then(|v| v.split_once(';')) {
            if let Ok(q) = arg.parse::<f64>() {
                slant = q.to_radians();
                rest = tail;
            }
        }
        let mut out = String::new();
        if (width - 1.0).abs() > 1e-10 {
            out.push_str(&format!("\\W{width}x;"));
        }
        let oblique = self.oblique(slant).to_degrees();
        if oblique.abs() > 1e-9 {
            out.push_str(&format!("\\Q{oblique};"));
        }
        // Inline absolute heights and widths override the parent size.
        while let Some((head, code)) = rest.split_once('\\') {
            out.push_str(head);
            out.push('\\');
            if let Some(tail) = code.strip_prefix('\\') {
                out.push('\\');
                rest = tail;
                continue;
            }
            if let Some((command, tail)) = code.split_once(';') {
                if matches!(command.as_bytes().first(), Some(b'H' | b'W' | b'Q')) {
                    if let Ok(n) = command[1..].parse::<f64>() {
                        let adjusted = match command.as_bytes()[0] {
                            b'H' => n * self.height / self.default,
                            b'W' => n * self.width(),
                            _ => self.oblique(n.to_radians()).to_degrees(),
                        };
                        out.push_str(&format!("{}{adjusted};", &command[..1]));
                        rest = tail;
                        continue;
                    }
                }
            }
            rest = code;
        }
        out.push_str(rest);
        *value = out;
    }
}

// Adjust the glyph frame before the document maps the baseline, insertion
// and alignment points. INSERT owns its ATTRIBs in drawing coordinates.
fn lettering(
    t: &Transform,
    normal: Vector3,
    rotation: f64,
    flags: &mut i16,
    height: &mut f64,
    width: &mut f64,
    oblique: &mut f64,
) {
    if normal.z.abs() <= 0.999999 {
        return;
    }
    let down = normal.z < 0.0;
    let angle = if down {
        std::f64::consts::PI - rotation
    } else {
        rotation
    };
    let Some(f) = Frame::new(t, angle) else {
        return;
    };
    let reversed = (*flags & 6).count_ones() == 1;
    let f = f.with_reversed_up(down ^ reversed);
    if f.reflected {
        *flags ^= 4;
    }
    *height *= f.height / f.default;
    *width *= f.width();
    *oblique = f.oblique(*oblique);
}

fn paragraph(t: &Transform, text: &mut document::entities::MText) {
    if text.normal.z.abs() <= 0.999999 {
        return;
    }
    let Some(f) = Frame::new(t, text.rotation) else {
        return;
    };
    let f = f.with_reversed_up(text.normal.z < 0.0);
    // MTEXT stores a world-space reading direction. Its normal selects
    // the side of that line where the glyphs stand.
    if f.reflected {
        text.normal = -text.normal;
    }
    text.height *= f.height / f.default;
    text.rectangle_width *= f.along / f.default;
    if let Some(h) = &mut text.rectangle_height {
        *h *= f.height / f.default;
    }
    f.format(&mut text.value);
}

fn attribute(t: &Transform, v: &mut document::entities::AttributeEntity) {
    lettering(
        t,
        v.normal,
        v.rotation,
        &mut v.text_generation_flags,
        &mut v.height,
        &mut v.width_factor,
        &mut v.oblique_angle,
    );
    if let Some(m) = v.embedded_mtext.as_deref_mut() {
        paragraph(t, m);
    }
}

pub(super) fn transform(entity: &mut EntityType, t: &Transform) {
    match entity {
        EntityType::Hatch(hatch) => return crate::entities::hatch::place_hatch(hatch, t),
        EntityType::Arc(_) | EntityType::Circle(_) => {
            return crate::modules::draw::modify::refedit::place_reshaping(entity, t);
        }
        EntityType::Text(v) => lettering(
            t,
            v.normal,
            v.rotation,
            &mut v.generation_flags,
            &mut v.height,
            &mut v.width_factor,
            &mut v.oblique_angle,
        ),
        EntityType::MText(v) => paragraph(t, v),
        EntityType::AttributeEntity(v) => attribute(t, v),
        EntityType::AttributeDefinition(v) => {
            lettering(
                t,
                v.normal,
                v.rotation,
                &mut v.text_generation_flags,
                &mut v.height,
                &mut v.width_factor,
                &mut v.oblique_angle,
            );
            if let Some(m) = v.embedded_mtext.as_deref_mut() {
                paragraph(t, m);
            }
        }
        EntityType::Insert(v) => {
            for a in &mut v.attributes {
                attribute(t, a);
            }
        }
        _ => {}
    }
    let frame = match &*entity {
        EntityType::MultiLeader(v) => {
            let axis = v.context.text_direction;
            Frame::new(
                t,
                if axis.x.abs() + axis.y.abs() > 1e-12 {
                    axis.y.atan2(axis.x)
                } else {
                    v.context.text_rotation
                },
            )
            .map(|f| f.with_reversed_up(v.context.text_normal.z < 0.0))
        }
        _ => None,
    };
    entity.as_entity_mut().apply_transform(t);
    let Some(f) = frame else {
        return;
    };
    let high = f.height / f.default;
    let wide = f.along / f.default;
    if let EntityType::MultiLeader(leader) = entity {
        let ctx = &mut leader.context;
        if f.reflected && ctx.text_normal.z.abs() > 0.999999 {
            ctx.text_normal = -ctx.text_normal;
            let axis = ctx.text_direction;
            if axis.x.hypot(axis.y) > 1e-12 {
                // This angle, unlike the stored direction, is in OCS.
                ctx.text_rotation = axis.y.atan2(axis.x * ctx.text_normal.z.signum());
            }
        }
        // DWG only provides a scalar arrow size. Preserve its area,
        // also for multi-leaders whose arrows point in different directions.
        let arrow = (f.along * f.height).sqrt() / f.default;
        leader.arrowhead_size *= arrow;
        ctx.arrowhead_size *= arrow;
        leader.text_height *= high;
        ctx.text_height *= high;
        ctx.text_boundary_height *= high;
        ctx.text_width *= wide;
        ctx.landing_gap *= wide;
        leader.dogleg_length *= wide;
        for root in &mut ctx.leader_roots {
            root.landing_distance *= wide;
        }
        f.format(&mut ctx.text_string);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::draw::modify::refedit::inverse_placement;
    use document::entities::{Insert, Text};

    #[test]
    fn refedit_mirrored_block_attributes_keep_their_glyph_frame() {
        for (x, y) in [(-0.001, 0.001), (0.001, -0.002)] {
            let map = Insert::new("Bridge", Vector3::ZERO)
                .with_scale(x, y, 1.)
                .get_transform();
            let inverse = inverse_placement(&map).unwrap();
            let mut marker = Insert::new("Station", Vector3::ZERO);
            let mut a = document::entities::AttributeEntity::new("KM".into(), "34+835.24".into());
            a.height = 500.;
            a.width_factor = 0.8;
            a.insertion_point = Vector3::new(4., 6., 0.);
            marker.attributes.push(a.clone());
            let mut item = EntityType::Insert(Box::new(marker));
            transform(&mut item, &map);
            let EntityType::Insert(work) = &item else {
                unreachable!()
            };
            let attr = &work.attributes[0];
            assert_eq!(attr.text_generation_flags, 4);
            assert!((attr.height - y.abs() * a.height).abs() < 1e-10);
            assert!((attr.width_factor - (x / y).abs() * a.width_factor).abs() < 1e-10);
            assert!((attr.insertion_point - map.apply(a.insertion_point)).length() < 1e-9);
            transform(&mut item, &inverse);
            let EntityType::Insert(back) = item else {
                unreachable!()
            };
            let b = &back.attributes[0];
            assert_eq!(b.text_generation_flags, a.text_generation_flags);
            assert!(
                (b.height - a.height).abs() < 1e-9
                    && (b.width_factor - a.width_factor).abs() < 1e-9
            );
            assert!((b.insertion_point - a.insertion_point).length() < 1e-9);
        }
    }

    #[test]
    fn refedit_mirrored_text_keeps_its_insertion_and_reading_side() {
        for (x, y) in [(-0.001, 0.001), (0.001, -0.001), (-2.0, 1.0), (1.0, -2.0)] {
            let map = Insert::new("Bridge", Vector3::new(73.0, -29.0, 0.0))
                .with_scale(x, y, 1.0)
                .with_rotation(0.31)
                .get_transform();
            let inverse = inverse_placement(&map).unwrap();
            assert!(needs_frame(&map) && needs_frame(&inverse));
            let mut initial = Text::new();
            initial.height = 2.5;
            initial.insertion_point = Vector3::new(3.0, 4.0, 0.0);
            initial.width_factor = 0.8;
            initial.rotation = 0.53;
            initial.oblique_angle = 0.12;
            for flags in [0, 2, 4, 6] {
                initial.generation_flags = flags;
                let mut item = EntityType::Text(Box::new(initial.clone()));
                transform(&mut item, &map);
                let EntityType::Text(working) = &item else {
                    unreachable!()
                };
                assert_eq!(working.generation_flags, flags ^ 4);
                assert!(
                    (working.insertion_point - map.apply(initial.insertion_point)).length() < 1e-8
                );
                transform(&mut item, &inverse);
                let EntityType::Text(back) = item else {
                    unreachable!()
                };
                assert_eq!(back.generation_flags, flags);
                assert!((back.height - initial.height).abs() < 1e-9);
                assert!((back.width_factor - initial.width_factor).abs() < 1e-9);
                assert!((back.oblique_angle - initial.oblique_angle).abs() < 1e-9);
                assert!((back.rotation - initial.rotation).cos() > 1.0 - 1e-9);
                assert!((back.insertion_point - initial.insertion_point).length() < 1e-8);
            }
        }
    }

    #[test]
    fn refedit_reflected_paragraph_returns_to_its_original_plane() {
        for (x, y) in [(-1.0, 1.0), (1.0, -1.0), (-2.0, 1.0), (1.0, -2.0)] {
            let map = Insert::new("Bridge", Vector3::ZERO)
                .with_scale(x, y, 1.0)
                .get_transform();
            let inverse = inverse_placement(&map).unwrap();
            let mut paragraph = document::entities::MText::new();
            paragraph.height = 2.5;
            paragraph.rotation = 0.45;
            paragraph.value = "Note".into();
            let mut item = EntityType::MText(Box::new(paragraph.clone()));
            transform(&mut item, &map);
            let EntityType::MText(work) = &item else {
                unreachable!()
            };
            assert_eq!(work.normal, -Vector3::UNIT_Z);
            transform(&mut item, &inverse);
            let EntityType::MText(back) = item else {
                unreachable!()
            };
            assert_eq!(back.normal, Vector3::UNIT_Z);
            assert_eq!(back.value, paragraph.value);
            assert!((back.height - paragraph.height).abs() < 1e-9);
            assert!((back.rotation - paragraph.rotation).cos() > 1.0 - 1e-9);
        }
    }

    #[test]
    fn refedit_text_axes_follow_a_rotated_unequal_insert_and_its_inverse() {
        for (x, y) in [(0.002, 0.001), (1.0, 2.0), (3.0, 1.0)] {
            let map = Insert::new("Bridge", Vector3::new(73.0, -29.0, 0.0))
                .with_scale(x, y, 1.0)
                .with_rotation(0.61)
                .get_transform();
            let inverse = inverse_placement(&map).unwrap();
            assert!(needs_frame(&map));
            for angle in [0.0, 0.53, std::f64::consts::FRAC_PI_2] {
                let mut initial = Text::new();
                initial.height = 2.5;
                initial.width_factor = 0.7;
                initial.oblique_angle = 0.1;
                initial.rotation = angle;
                let mut item = EntityType::Text(Box::new(initial.clone()));
                transform(&mut item, &map);
                let EntityType::Text(working) = &item else {
                    unreachable!()
                };
                // For these two angles the parallel and normal scales are known.
                if angle == 0.0 {
                    assert!((working.height - 2.5 * y).abs() < 1e-10);
                    assert!((working.width_factor - 0.7 * x / y).abs() < 1e-10);
                } else if angle == std::f64::consts::FRAC_PI_2 {
                    assert!((working.height - 2.5 * x).abs() < 1e-10);
                }
                transform(&mut item, &inverse);
                let EntityType::Text(back) = item else {
                    unreachable!()
                };
                assert!((back.height - 2.5).abs() < 1e-9);
                assert!((back.width_factor - 0.7).abs() < 1e-9);
                assert!((back.oblique_angle - 0.1).abs() < 1e-9);
                assert!((back.rotation - angle).sin().abs() < 1e-9);
            }
        }
    }

    #[test]
    fn refedit_mtext_compensation_cancels_without_accumulating_codes() {
        let map = Insert::new("Bridge", Vector3::ZERO)
            .with_scale(2.0, 1.0, 1.0)
            .get_transform();
        let inverse = inverse_placement(&map).unwrap();
        let mut text = document::entities::MText::new();
        text.height = 3.0;
        text.value = r"Bridge\P{\W0.5;width}\\W".into();
        let mut item = EntityType::MText(Box::new(text.clone()));
        for _ in 0..3 {
            transform(&mut item, &map);
            transform(&mut item, &inverse);
        }
        let EntityType::MText(back) = item else {
            unreachable!()
        };
        assert_eq!(back.value, text.value);
        assert!((back.height - text.height).abs() < 1e-9);
    }
}
