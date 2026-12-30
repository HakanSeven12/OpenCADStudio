//! The letters of a line of text out of a block that a reference stretches.
//!
//! The library sizes them by what the reference does along its own X axis and
//! nothing else. A line of text has a height, a width factor and a slant, which
//! together hold any stretch in its plane.

use document::types::{Matrix3, Transform, Vector3};
use document::EntityType;

/// The three, as a text stores them.
#[derive(Clone, Copy)]
pub(super) struct Letters {
    height: f64,
    width_factor: f64,
    oblique: f64,
}

impl Letters {
    /// Those of `entity` after `transform`; nothing for other objects, and for a
    /// transform that keeps every shape or lays the text on its side.
    pub(super) fn after(entity: &EntityType, transform: &Transform) -> Option<Self> {
        let (was, rotation, normal, flags) = match entity {
            EntityType::Text(text) => (
                Letters {
                    height: text.height,
                    width_factor: text.width_factor,
                    oblique: text.oblique_angle,
                },
                text.rotation,
                text.normal,
                text.generation_flags,
            ),
            EntityType::AttributeDefinition(tag) if tag.embedded_mtext.is_none() => (
                Letters {
                    height: tag.height,
                    width_factor: tag.width_factor,
                    oblique: tag.oblique_angle,
                },
                tag.rotation,
                tag.normal,
                tag.text_generation_flags,
            ),
            _ => return None,
        };
        let plane = Matrix3::arbitrary_axis(normal) * Matrix3::rotation_z(rotation);
        let [along, up] =
            [Vector3::UNIT_X, Vector3::UNIT_Y].map(|axis| transform.apply_rotation(plane * axis));
        let size = along.length();
        if size <= 0.0 || (up.length() - size).abs() <= 1e-9 * size && along.dot(&up).abs() <= 1e-9 * size * size {
            return None;
        }
        // Letters shown backward or upside down lean the other way.
        let lean = if matches!(flags & 6, 2 | 4) { -1.0 } else { 1.0 };
        let direction = along * (1.0 / size);
        let up = up + along * (lean * was.oblique.tan());
        let shift = up.dot(&direction);
        let rise = (up - direction * shift).length();
        if rise <= 1e-9 * size {
            return None;
        }
        Some(Letters {
            height: was.height * rise,
            width_factor: was.width_factor * size / rise,
            oblique: lean * (shift / rise).atan(),
        })
    }

    pub(super) fn set(self, entity: &mut EntityType) {
        let (height, width_factor, oblique) = match entity {
            EntityType::Text(text) => {
                (&mut text.height, &mut text.width_factor, &mut text.oblique_angle)
            }
            EntityType::AttributeDefinition(tag) => {
                (&mut tag.height, &mut tag.width_factor, &mut tag.oblique_angle)
            }
            _ => return,
        };
        (*height, *width_factor, *oblique) = (self.height, self.width_factor, self.oblique);
    }
}
