// Geometric frames and transforms applied to entities.
//
// Shared by entity code, the scene and interactive commands.

use document::EntityType;
use glam::DVec3;

mod apply;
pub use apply::*;
mod letters;
mod orient;
pub use orient::*;
mod place;
pub use place::*;
mod solids;
pub mod stretch_area;
pub use stretch_area::*;
pub mod stretch_plan;
pub use stretch_plan::*;

// ── Working plane ─────────────────────────────────────────────────────────

/// Full-precision coordinate frame used by interactive commands.
///
/// Points delivered to commands remain WCS points. Commands that construct
/// planar geometry use this frame for their local calculations, then convert
/// the result back to WCS for storage and preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkingPlane {
    pub origin: DVec3,
    pub x: DVec3,
    pub y: DVec3,
    pub z: DVec3,
}

impl Default for WorkingPlane {
    fn default() -> Self {
        Self {
            origin: DVec3::ZERO,
            x: DVec3::X,
            y: DVec3::Y,
            z: DVec3::Z,
        }
    }
}

impl WorkingPlane {
    pub fn is_identity(self) -> bool {
        self.origin.abs_diff_eq(DVec3::ZERO, 1e-12)
            && self.x.abs_diff_eq(DVec3::X, 1e-12)
            && self.y.abs_diff_eq(DVec3::Y, 1e-12)
            && self.z.abs_diff_eq(DVec3::Z, 1e-12)
    }

    pub fn new(origin: DVec3, x: DVec3, y: DVec3) -> Self {
        let x = x.normalize_or(DVec3::X);
        let raw_y = y.normalize_or(DVec3::Y);
        let fallback = if x.dot(DVec3::Z).abs() < 0.999 {
            DVec3::Z
        } else {
            DVec3::Y
        };
        let z = x.cross(raw_y).normalize_or(x.cross(fallback).normalize());
        let y = z.cross(x).normalize();
        Self { origin, x, y, z }
    }

    /// The object coordinates the format derives from a normal: those of the
    /// drawing for one that points up.
    pub fn of_normal(normal: DVec3) -> Self {
        let z = normal.normalize_or(DVec3::Z);
        if z.abs_diff_eq(DVec3::Z, 1e-10) {
            return Self::default();
        }
        let (x, y) = ocs_axes(z.into());
        Self {
            origin: DVec3::ZERO,
            x: x.into(),
            y: y.into(),
            z,
        }
    }

    /// The parallel plane through `point`, with the same axes and the origin
    /// straight above or below this one's.
    pub fn at_height_of(self, point: DVec3) -> Self {
        let height = self.to_local(point).z;
        Self {
            origin: self.origin + self.z * height,
            ..self
        }
    }

    pub fn to_world(self, point: DVec3) -> DVec3 {
        self.origin + self.x * point.x + self.y * point.y + self.z * point.z
    }

    pub fn to_local(self, point: DVec3) -> DVec3 {
        let delta = point - self.origin;
        DVec3::new(delta.dot(self.x), delta.dot(self.y), delta.dot(self.z))
    }

    pub fn vector_to_world(self, vector: DVec3) -> DVec3 {
        self.x * vector.x + self.y * vector.y + self.z * vector.z
    }

    pub fn vector_to_local(self, vector: DVec3) -> DVec3 {
        DVec3::new(vector.dot(self.x), vector.dot(self.y), vector.dot(self.z))
    }

    pub fn angle(self, from: DVec3, to: DVec3) -> Option<f64> {
        let direction = self.vector_to_local(to - from);
        (direction.x.hypot(direction.y) > f64::EPSILON).then(|| direction.y.atan2(direction.x))
    }

    pub fn to_world_transform(self) -> document::types::Transform {
        use document::types::{Matrix4, Transform};
        Transform::from_matrix(Matrix4 {
            m: [
                [self.x.x, self.y.x, self.z.x, self.origin.x],
                [self.x.y, self.y.y, self.z.y, self.origin.y],
                [self.x.z, self.y.z, self.z.z, self.origin.z],
                [0.0, 0.0, 0.0, 1.0],
            ],
        })
    }

    pub fn to_local_transform(self) -> document::types::Transform {
        use document::types::{Matrix4, Transform};
        Transform::from_matrix(Matrix4 {
            m: [
                [self.x.x, self.x.y, self.x.z, -self.origin.dot(self.x)],
                [self.y.x, self.y.y, self.y.z, -self.origin.dot(self.y)],
                [self.z.x, self.z.y, self.z.z, -self.origin.dot(self.z)],
                [0.0, 0.0, 0.0, 1.0],
            ],
        })
    }

    pub fn place_entity(self, mut entity: EntityType) -> EntityType {
        crate::entities::dispatch::apply_transform(
            &mut entity,
            &EntityTransform::Affine(self.to_world_transform()),
        );
        if let EntityType::Dimension(dimension) = &mut entity {
            self.record_in_dimension(dimension);
        }
        entity
    }

    /// Stores the direction of this plane's X axis in a dimension that was
    /// worked out in it. An ordinate dimension measures along that axis, and
    /// the text of every dimension reads upright by it. Moving the finished
    /// dimension does not do this: a rotated one keeps the axis it was drawn
    /// with.
    fn record_in_dimension(self, dimension: &mut document::entities::Dimension) {
        let normal = dimension.base().normal;
        let (x, y) = ocs_axes((normal.x, normal.y, normal.z));
        let along = |axis: (f64, f64, f64)| self.x.dot(DVec3::new(axis.0, axis.1, axis.2));
        // Subtracted, so the world's own axis is 0 and not -0.
        dimension.base_mut().horizontal_direction = 0.0 - along(y).atan2(along(x));
        if let document::entities::Dimension::Ordinate(ordinate) = dimension {
            ordinate.refresh_measurement();
        }
    }
}

// ── Transform ─────────────────────────────────────────────────────────────

/// A geometric transformation applied to existing entities.
#[derive(Clone)]
pub enum EntityTransform {
    /// Move every point by the given world-space delta.
    Translate(DVec3),
    /// Rotate around the axis through `center`.
    Rotate {
        center: DVec3,
        axis: DVec3,
        angle_rad: f64,
    },
    /// Uniform scale from `center` by `factor`.
    Scale { center: DVec3, factor: f64 },
    /// Mirror through the plane containing `p1`→`p2` and the working normal.
    Mirror {
        p1: DVec3,
        p2: DVec3,
        working_normal: DVec3,
    },
    /// General affine transform. Used when a complete UCS basis must be baked
    /// into block-local geometry instead of stored as drawing UCS state.
    Affine(document::types::Transform),
}

#[cfg(test)]
mod working_plane_tests {
    use super::*;

    fn placed(plane: WorkingPlane, dimension: document::entities::Dimension) -> document::entities::Dimension {
        let EntityType::Dimension(placed) =
            plane.place_entity(EntityType::Dimension(Box::new(dimension)))
        else {
            panic!("a dimension stays a dimension");
        };
        *placed
    }

    #[test]
    fn an_ordinate_dimension_measures_from_the_ucs_it_is_drawn_in() {
        use document::entities::{Dimension, DimensionOrdinate};
        use document::types::Vector3;
        let (sin, cos) = 30f64.to_radians().sin_cos();
        let origin = DVec3::new(100.0, 50.0, 7.0);
        for plane in [
            WorkingPlane::new(origin, DVec3::X, DVec3::Y),
            WorkingPlane::new(origin, DVec3::new(cos, sin, 0.0), DVec3::new(-sin, cos, 0.0)),
            WorkingPlane::new(origin, DVec3::NEG_X, DVec3::NEG_Y),
            WorkingPlane::new(origin, DVec3::X, DVec3::Z),
            WorkingPlane::new(origin, DVec3::new(0.0, cos, sin), DVec3::NEG_X),
        ] {
            for (is_x, expected) in [(true, 3.0), (false, 4.0)] {
                let Dimension::Ordinate(ordinate) = placed(
                    plane,
                    Dimension::Ordinate(DimensionOrdinate::new(
                        Vector3::new(3.0, 4.0, 0.0),
                        Vector3::new(6.0, 9.0, 0.0),
                        is_x,
                    )),
                ) else {
                    panic!("an ordinate dimension stays one");
                };
                let measured = ordinate.base.actual_measurement;
                assert!((measured - expected).abs() < 1e-9, "{plane:?}: {measured}");
            }
        }
    }

    #[test]
    fn a_dimension_records_the_direction_of_its_ucs() {
        use document::entities::{Dimension, DimensionLinear};
        use document::types::Vector3;
        let linear = || {
            Dimension::Linear(DimensionLinear::new(
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(10.0, 0.0, 0.0),
            ))
        };
        let world = placed(WorkingPlane::default(), linear());
        assert_eq!(world.base().horizontal_direction.to_bits(), 0f64.to_bits());
        let turned = placed(
            WorkingPlane::new(DVec3::ZERO, DVec3::Y, DVec3::NEG_X),
            linear(),
        );
        let quarter = std::f64::consts::FRAC_PI_2;
        assert!((turned.base().horizontal_direction + quarter).abs() < 1e-12);
    }

    #[test]
    fn translated_and_rotated_frame_round_trips_points_and_vectors() {
        let plane = WorkingPlane::new(
            DVec3::new(125_000.25, -42_000.5, 810.75),
            DVec3::new(0.0, 1.0, 0.0),
            DVec3::new(0.0, 0.0, 1.0),
        );
        let local = DVec3::new(12.5, -3.25, 7.75);
        let vector = DVec3::new(-2.0, 5.0, 1.5);

        assert!(plane
            .to_local(plane.to_world(local))
            .abs_diff_eq(local, 1e-9));
        assert!(plane
            .vector_to_local(plane.vector_to_world(vector))
            .abs_diff_eq(vector, 1e-12));
    }
}
