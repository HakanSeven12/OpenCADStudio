//! SPHERE: what a typed answer, a point and the moving cursor do.

use super::*;

impl PrimitiveCommand {
    pub(super) fn on_sphere_text(&mut self, raw: &str) -> Option<CmdResult> {
        let token = raw.trim();
        let upper = token.to_uppercase();
        match self.sphere_step {
            SphereStep::Center if upper == "3P" => {
                self.sphere_step = SphereStep::ThreePointFirst;
                Some(CmdResult::NeedPoint)
            }
            SphereStep::Center if upper == "2P" => {
                self.sphere_step = SphereStep::TwoPointFirst;
                Some(CmdResult::NeedPoint)
            }
            SphereStep::Center if matches!(upper.as_str(), "T" | "TTR") => {
                self.sphere_step = SphereStep::TtrFirst;
                Some(CmdResult::NeedPoint)
            }
            SphereStep::Radius(center) if matches!(upper.as_str(), "D" | "DIAMETER") => {
                self.sphere_step = SphereStep::Diameter(center);
                Some(CmdResult::NeedPoint)
            }
            SphereStep::Radius(center) => {
                let radius = crate::entities::common::parse_typed_length(token)?;
                Some(self.commit_sphere(center, radius))
            }
            SphereStep::Diameter(center) => {
                let diameter = crate::entities::common::parse_typed_length(token)?;
                Some(self.commit_sphere(center, diameter * 0.5))
            }
            SphereStep::TtrRadius { .. } => {
                let radius = crate::entities::common::parse_typed_length(token)?;
                Some(self.sphere_ttr_result(radius))
            }
            _ => None,
        }
    }

    pub(super) fn on_sphere_point(&mut self, pt: DVec3) -> CmdResult {
        let local = self.plane.to_local(pt);
        if !local.is_finite() {
            return CmdResult::NeedPoint;
        }
        match self.sphere_step {
            SphereStep::Center => {
                self.sphere_step = SphereStep::Radius(local);
                CmdResult::NeedPoint
            }
            SphereStep::Radius(center) => self.commit_sphere(center, center.distance(local)),
            SphereStep::Diameter(center) => {
                self.commit_sphere(center, center.distance(local) * 0.5)
            }
            SphereStep::TwoPointFirst => {
                self.sphere_step = SphereStep::TwoPointSecond(local);
                CmdResult::NeedPoint
            }
            SphereStep::TwoPointSecond(first) => {
                self.commit_sphere((first + local) * 0.5, first.distance(local) * 0.5)
            }
            SphereStep::ThreePointFirst => {
                self.sphere_step = SphereStep::ThreePointSecond(local);
                CmdResult::NeedPoint
            }
            SphereStep::ThreePointSecond(first) => {
                self.sphere_step = SphereStep::ThreePointThird(first, local);
                CmdResult::NeedPoint
            }
            SphereStep::ThreePointThird(first, second) => {
                let Some((center, radius)) = sphere_through_three_points(first, second, local)
                else {
                    return CmdResult::NeedPoint;
                };
                self.commit_sphere(center, radius)
            }
            SphereStep::TtrRadius { second_hit, .. } => {
                self.sphere_ttr_result(second_hit.distance(local))
            }
            SphereStep::TtrFirst | SphereStep::TtrSecond { .. } => CmdResult::NeedPoint,
        }
    }

    pub(super) fn sphere_mouse_move(&self, pt: DVec3) -> Option<WireModel> {
        let local = self.plane.to_local(pt);
        if !local.is_finite() {
            return None;
        }
        match self.sphere_step {
            SphereStep::Radius(center) => self.sphere_preview(center, center.distance(local)),
            SphereStep::Diameter(center) => {
                self.sphere_preview(center, center.distance(local) * 0.5)
            }
            SphereStep::TwoPointSecond(first) => {
                self.sphere_preview((first + local) * 0.5, first.distance(local) * 0.5)
            }
            SphereStep::ThreePointSecond(first) => {
                self.sphere_preview((first + local) * 0.5, first.distance(local) * 0.5)
            }
            SphereStep::ThreePointThird(first, second) => {
                let (center, radius) = sphere_through_three_points(first, second, local)?;
                self.sphere_preview(center, radius)
            }
            SphereStep::TtrRadius {
                first,
                second,
                first_hit,
                second_hit,
            } => {
                let radius = second_hit.distance(local);
                let hint = (first_hit + second_hit) * 0.5;
                let center =
                    closest_sphere_center(&sphere_ttr_centers(first, second, radius), hint)?;
                self.sphere_preview(center, radius)
            }
            _ => None,
        }
    }
}
