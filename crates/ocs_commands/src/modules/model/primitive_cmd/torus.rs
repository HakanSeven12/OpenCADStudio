//! TORUS: what a typed answer, a point and the moving cursor do.

use super::*;

impl PrimitiveCommand {
    pub(super) fn on_torus_text(&mut self, raw: &str) -> Option<CmdResult> {
        let token = raw.trim();
        let upper = token.to_uppercase();
        match self.torus_step {
            TorusStep::Center if upper == "3P" => {
                self.torus_step = TorusStep::ThreePointFirst;
                Some(CmdResult::NeedPoint)
            }
            TorusStep::Center if upper == "2P" => {
                self.torus_step = TorusStep::TwoPointFirst;
                Some(CmdResult::NeedPoint)
            }
            TorusStep::Center if matches!(upper.as_str(), "T" | "TTR") => {
                self.torus_step = TorusStep::TtrFirst;
                Some(CmdResult::NeedPoint)
            }
            TorusStep::Radius(center) if matches!(upper.as_str(), "D" | "DIAMETER") => {
                self.torus_step = TorusStep::Diameter(center);
                Some(CmdResult::NeedPoint)
            }
            TorusStep::Radius(center) => {
                let radius = crate::entities::common::parse_typed_length(token)?;
                Some(self.set_torus_major_radius(center, radius))
            }
            TorusStep::Diameter(center) => {
                let diameter = crate::entities::common::parse_typed_length(token)?;
                Some(self.set_torus_major_radius(center, diameter * 0.5))
            }
            TorusStep::TtrRadius { .. } => {
                let radius = crate::entities::common::parse_typed_length(token)?;
                Some(self.torus_ttr_result(radius))
            }
            TorusStep::TubeRadius {
                center,
                major_radius,
            } if matches!(upper.as_str(), "2P" | "2POINT") => {
                self.torus_step = TorusStep::TubeTwoPointFirst {
                    center,
                    major_radius,
                };
                Some(CmdResult::NeedPoint)
            }
            TorusStep::TubeRadius {
                center,
                major_radius,
            } if matches!(upper.as_str(), "D" | "DIAMETER") => {
                self.torus_step = TorusStep::TubeDiameter {
                    center,
                    major_radius,
                };
                Some(CmdResult::NeedPoint)
            }
            TorusStep::TubeRadius {
                center,
                major_radius,
            } => {
                let radius = crate::entities::common::parse_typed_length(token)?;
                Some(self.commit_torus(center, major_radius, radius))
            }
            TorusStep::TubeDiameter {
                center,
                major_radius,
            } => {
                let diameter = crate::entities::common::parse_typed_length(token)?;
                Some(self.commit_torus(center, major_radius, diameter * 0.5))
            }
            _ => None,
        }
    }

    pub(super) fn on_torus_point(&mut self, pt: DVec3) -> CmdResult {
        let local = self.plane.to_local(pt);
        if !local.is_finite() {
            return CmdResult::NeedPoint;
        }
        match self.torus_step {
            TorusStep::Center => {
                self.torus_step = TorusStep::Radius(local);
                CmdResult::NeedPoint
            }
            TorusStep::Radius(center) => {
                self.set_torus_major_radius(center, center.distance(local))
            }
            TorusStep::Diameter(center) => {
                self.set_torus_major_radius(center, center.distance(local) * 0.5)
            }
            TorusStep::TwoPointFirst => {
                self.torus_step = TorusStep::TwoPointSecond(local);
                CmdResult::NeedPoint
            }
            TorusStep::TwoPointSecond(first) => {
                self.set_torus_major_radius((first + local) * 0.5, first.distance(local) * 0.5)
            }
            TorusStep::ThreePointFirst => {
                self.torus_step = TorusStep::ThreePointSecond(local);
                CmdResult::NeedPoint
            }
            TorusStep::ThreePointSecond(first) => {
                self.torus_step = TorusStep::ThreePointThird(first, local);
                CmdResult::NeedPoint
            }
            TorusStep::ThreePointThird(first, second) => {
                let Some((center, radius)) = sphere_through_three_points(first, second, local)
                else {
                    return CmdResult::NeedPoint;
                };
                self.set_torus_major_radius(center, radius)
            }
            TorusStep::TtrRadius { second_hit, .. } => {
                self.torus_ttr_result(second_hit.distance(local))
            }
            TorusStep::TubeRadius {
                center,
                major_radius,
            } => self.commit_torus(center, major_radius, center.distance(local)),
            TorusStep::TubeDiameter {
                center,
                major_radius,
            } => self.commit_torus(center, major_radius, center.distance(local) * 0.5),
            TorusStep::TubeTwoPointFirst {
                center,
                major_radius,
            } => {
                self.torus_step = TorusStep::TubeTwoPointSecond {
                    center,
                    major_radius,
                    first: local,
                };
                CmdResult::NeedPoint
            }
            TorusStep::TubeTwoPointSecond {
                center,
                major_radius,
                first,
            } => self.commit_torus(center, major_radius, first.distance(local) * 0.5),
            TorusStep::TtrFirst | TorusStep::TtrSecond { .. } => CmdResult::NeedPoint,
        }
    }

    pub(super) fn torus_mouse_move(&self, pt: DVec3) -> Option<WireModel> {
        let local = self.plane.to_local(pt);
        if !local.is_finite() {
            return None;
        }
        match self.torus_step {
            TorusStep::Radius(center) => self.torus_preview(
                center,
                center.distance(local),
                self.torus_defaults.minor_radius,
            ),
            TorusStep::Diameter(center) => self.torus_preview(
                center,
                center.distance(local) * 0.5,
                self.torus_defaults.minor_radius,
            ),
            TorusStep::TwoPointSecond(first) | TorusStep::ThreePointSecond(first) => self
                .torus_preview(
                    (first + local) * 0.5,
                    first.distance(local) * 0.5,
                    self.torus_defaults.minor_radius,
                ),
            TorusStep::ThreePointThird(first, second) => {
                let (center, radius) = sphere_through_three_points(first, second, local)?;
                self.torus_preview(center, radius, self.torus_defaults.minor_radius)
            }
            TorusStep::TtrRadius {
                first,
                second,
                first_hit,
                second_hit,
            } => {
                let radius = second_hit.distance(local);
                let hint = (first_hit + second_hit) * 0.5;
                let center =
                    closest_sphere_center(&sphere_ttr_centers(first, second, radius), hint)?;
                self.torus_preview(center, radius, self.torus_defaults.minor_radius)
            }
            TorusStep::TubeRadius {
                center,
                major_radius,
            } => self.torus_preview(center, major_radius, center.distance(local)),
            TorusStep::TubeDiameter {
                center,
                major_radius,
            } => self.torus_preview(center, major_radius, center.distance(local) * 0.5),
            TorusStep::TubeTwoPointSecond {
                center,
                major_radius,
                first,
            } => self.torus_preview(center, major_radius, first.distance(local) * 0.5),
            _ => None,
        }
    }
}
