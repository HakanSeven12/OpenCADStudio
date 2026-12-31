//! BOX and WEDGE: what a typed answer, a point and the moving cursor do.

use super::*;

impl PrimitiveCommand {
    pub(super) fn on_box_text(&mut self, raw: &str) -> Option<CmdResult> {
        let token = raw.trim();
        let upper = token.to_uppercase();
        match self.box_step {
            BoxStep::FirstCorner if matches!(upper.as_str(), "C" | "CENTER") => {
                self.box_centered = true;
                self.box_step = BoxStep::CenterPoint;
                Some(CmdResult::NeedPoint)
            }
            BoxStep::OppositeCorner if matches!(upper.as_str(), "C" | "CUBE") => {
                self.box_step = BoxStep::CubeSize;
                Some(CmdResult::NeedPoint)
            }
            BoxStep::OppositeCorner if matches!(upper.as_str(), "L" | "LENGTH") => {
                self.box_step = BoxStep::Length;
                Some(CmdResult::NeedPoint)
            }
            BoxStep::Height if matches!(upper.as_str(), "2P" | "2POINT") => {
                self.box_step = BoxStep::HeightFirstPoint;
                Some(CmdResult::NeedPoint)
            }
            BoxStep::CubeSize => crate::entities::common::parse_typed_length(token)
                .and_then(|value| self.set_box_cube(value, 0.0)),
            BoxStep::Length => {
                let value = crate::entities::common::parse_typed_length(token)?;
                self.set_box_length(value, 0.0)
                    .then_some(CmdResult::NeedPoint)
            }
            BoxStep::Width => {
                let value = crate::entities::common::parse_typed_length(token)?;
                self.set_box_width(value, value)
                    .then_some(CmdResult::NeedPoint)
            }
            BoxStep::Height => {
                let value = crate::entities::common::parse_typed_length(token)?;
                (value.is_finite() && value.abs() >= 1e-6).then(|| self.commit(value))
            }
            _ => None,
        }
    }

    pub(super) fn on_box_point(&mut self, pt: DVec3) -> CmdResult {
        let local = self.plane.to_local(pt);
        if !local.is_finite() {
            return CmdResult::NeedPoint;
        }
        match self.box_step {
            BoxStep::FirstCorner | BoxStep::CenterPoint => {
                self.pts = vec![local];
                self.box_step = BoxStep::OppositeCorner;
                CmdResult::NeedPoint
            }
            BoxStep::OppositeCorner => {
                let height = local.z - self.pts[0].z;
                if !self.set_box_corner_footprint(local) {
                    CmdResult::NeedPoint
                } else if height.abs() >= 1e-6
                    && (self.shape == Shape::Wedge || !self.box_centered)
                {
                    // The other corner lies above or below the first one:
                    // the two corners span the whole box.
                    self.commit(height)
                } else {
                    CmdResult::NeedPoint
                }
            }
            BoxStep::CubeSize => {
                let delta = local - self.pts[0];
                let (size, angle) = if self.shape == Shape::Wedge {
                    (delta.x.hypot(delta.y), delta.y.atan2(delta.x))
                } else {
                    (delta.length(), 0.0)
                };
                self.set_box_cube(size, angle)
                    .unwrap_or(CmdResult::NeedPoint)
            }
            BoxStep::Length => {
                let delta = local - self.pts[0];
                if !self.set_box_length(delta.x.hypot(delta.y), delta.y.atan2(delta.x)) {
                    return CmdResult::NeedPoint;
                }
                CmdResult::NeedPoint
            }
            BoxStep::Width => {
                let delta = local - self.pts[0];
                let normal = DVec3::new(-self.box_angle.sin(), self.box_angle.cos(), 0.0);
                let signed = delta.dot(normal);
                if !self.set_box_width(signed, signed) {
                    return CmdResult::NeedPoint;
                }
                CmdResult::NeedPoint
            }
            BoxStep::Height => {
                let height = self.cursor_height(pt);
                if height.abs() < 1e-6 {
                    CmdResult::NeedPoint
                } else {
                    self.commit(height)
                }
            }
            BoxStep::HeightFirstPoint => {
                self.box_height_anchor = Some(local);
                self.box_step = BoxStep::HeightSecondPoint;
                CmdResult::NeedPoint
            }
            BoxStep::HeightSecondPoint => {
                let Some(first) = self.box_height_anchor else {
                    return CmdResult::NeedPoint;
                };
                let height = (local - first).length();
                if height < 1e-6 {
                    CmdResult::NeedPoint
                } else {
                    self.commit(height)
                }
            }
        }
    }

    pub(super) fn box_mouse_move(&self, pt: DVec3) -> Option<WireModel> {
        let local = self.plane.to_local(pt);
        if !local.is_finite() {
            return None;
        }
        match self.box_step {
            BoxStep::OppositeCorner => {
                let first = self.pts[0];
                let points = if self.box_centered {
                    let delta = local - first;
                    vec![
                        DVec3::new(first.x - delta.x.abs(), first.y - delta.y.abs(), first.z),
                        DVec3::new(first.x + delta.x.abs(), first.y + delta.y.abs(), first.z),
                    ]
                } else {
                    vec![first, local]
                };
                Some(self.place_preview(footprint_wire(Shape::Box, &points)))
            }
            BoxStep::CubeSize => {
                let delta = local - self.pts[0];
                let size = if self.shape == Shape::Wedge {
                    delta.x.hypot(delta.y)
                } else {
                    delta.length()
                }
                .max(1e-6);
                let mut preview = PrimitiveCommand::new(self.shape.name());
                preview.plane = self.plane;
                preview.pts = self.pts.clone();
                preview.box_length = Some(size);
                preview.box_width = Some(size);
                preview.box_width_sign = 1.0;
                if self.shape == Shape::Wedge {
                    preview.box_origin = Some(self.pts[0]);
                    preview.box_angle = delta.y.atan2(delta.x);
                } else {
                    preview.box_origin = Some(if self.box_centered {
                        self.pts[0] - DVec3::new(size * 0.5, size * 0.5, 0.0)
                    } else {
                        self.pts[0]
                    });
                }
                if self.shape == Shape::Wedge && self.box_centered {
                    let (sin, cos) = preview.box_angle.sin_cos();
                    let x_axis = DVec3::new(cos, sin, 0.0);
                    let y_axis = DVec3::new(-sin, cos, 0.0);
                    preview.box_origin =
                        Some(self.pts[0] - x_axis * size * 0.5 - y_axis * size * 0.5);
                }
                preview.rectangular_preview(size)
            }
            BoxStep::Length => Some(self.place_preview(wire(
                "primitive_preview",
                vec![self.pts[0].as_vec3().to_array(), local.as_vec3().to_array()],
            ))),
            BoxStep::Width => {
                let delta = local - self.pts[0];
                let normal = DVec3::new(-self.box_angle.sin(), self.box_angle.cos(), 0.0);
                let signed = delta.dot(normal);
                let mut preview = PrimitiveCommand::new(self.shape.name());
                preview.plane = self.plane;
                preview.pts = self.pts.clone();
                preview.box_origin = self.box_origin;
                preview.box_length = self.box_length;
                preview.box_width = Some(signed.abs().max(1e-6));
                preview.box_angle = self.box_angle;
                preview.box_width_sign = if signed < 0.0 { -1.0 } else { 1.0 };
                preview.rectangular_preview(1e-6)
            }
            BoxStep::Height => self.rectangular_preview(self.cursor_height(pt)),
            BoxStep::HeightSecondPoint => self.box_height_anchor.map(|first| {
                self.place_preview(wire(
                    "primitive_preview",
                    vec![first.as_vec3().to_array(), local.as_vec3().to_array()],
                ))
            }),
            _ => None,
        }
    }
}
