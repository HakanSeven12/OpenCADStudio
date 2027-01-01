// The plane TRIM and EXTEND work in (PROJMODE).
//
// Both commands cut and extend in plan view: every curve is read as its XY
// shape. With PROJMODE 1 that plane is the current UCS, with 2 the view. The
// drawing is turned into that plane when the command starts, the clicks are
// turned with it, and the edits and previews are turned back, so the plan-view
// code itself never has to know which plane it is in. Curves at different
// depths then meet where they cross on screen, and a circle drawn on a side
// plane is trimmed like one drawn on the floor.

use super::*;
use crate::command::result::DocumentEdit;
use crate::entities::transform::WorkingPlane;
use crate::entities::ucs_xform::UcsXform;

/// A lasso and the corners of a window, in the plan of a frame.
type FlatDrag = (Vec<[f64; 2]>, Option<([f64; 2], [f64; 2])>);

/// The UCS-like frame TRIM and EXTEND work in; `None` is world XY.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProjectionFrame(Option<UcsXform>);

impl ProjectionFrame {
    /// World XY stays the plain path.
    pub fn new(frame: UcsXform) -> Self {
        Self((!frame.is_identity()).then_some(frame))
    }

    pub fn is_world(&self) -> bool {
        self.0.is_none()
    }

    /// The frame's plane as `(normal, origin)`: clicks are taken on it, so an
    /// edge-on UCS cannot flatten them before they reach the command.
    pub fn plane(&self) -> Option<(DVec3, DVec3)> {
        self.0.map(|frame| {
            let (origin, _, _, normal) = frame.axes();
            (normal, origin)
        })
    }

    /// A world point (a click, a hover) in the frame.
    pub fn point(&self, point: DVec3) -> DVec3 {
        self.0.map_or(point, |frame| frame.to_ucs(point))
    }

    /// A marquee corner in the frame's plane; without a frame, in `plane`
    /// as the host projects it for every other command.
    pub fn flat(&self, point: DVec3, plane: &WorkingPlane) -> [f64; 2] {
        let local = match self.0 {
            Some(frame) => frame.to_ucs(point),
            None => plane.to_local(point),
        };
        [local.x, local.y]
    }

    /// A lasso and the corners of a window as [`Self::flat`] gives them.
    pub fn flat_drag(
        &self,
        fence: &[DVec3],
        window: Option<(DVec3, DVec3)>,
        plane: &WorkingPlane,
    ) -> FlatDrag {
        let flat = |point| self.flat(point, plane);
        (
            fence.iter().map(|point| flat(*point)).collect(),
            window.map(|(a, b)| (flat(a), flat(b))),
        )
    }

    /// The drawing's entities turned into the frame.
    pub fn entities_in(&self, entities: Vec<EntityType>) -> Vec<EntityType> {
        let Some(frame) = self.0 else {
            return entities;
        };
        let into = frame.to_ucs_transform();
        entities
            .into_iter()
            .map(|mut entity| {
                entity.as_entity_mut().apply_transform(&into);
                entity
            })
            .collect()
    }

    /// Entities made in the frame, turned back to world.
    pub fn entities_out(&self, entities: &mut [EntityType]) {
        let Some(frame) = self.0 else {
            return;
        };
        let back = frame.to_wcs_transform_at(frame.axes().0);
        for entity in entities {
            entity.as_entity_mut().apply_transform(&back);
        }
    }

    /// An edit made in the frame, turned back to world.
    pub fn result(&self, mut result: CmdResult) -> CmdResult {
        if self.is_world() {
            return result;
        }
        if let CmdResult::Edit(edit) = &mut result {
            match edit {
                DocumentEdit::ReplaceEntity(_, entities) => self.entities_out(entities),
                DocumentEdit::ReplaceMany(replacements, added) => {
                    for (_, entities) in replacements.iter_mut() {
                        self.entities_out(entities);
                    }
                    self.entities_out(added);
                }
                DocumentEdit::ReplaceManyContinue(replacements) => {
                    for (_, entities) in replacements.iter_mut() {
                        self.entities_out(entities);
                    }
                }
                _ => {}
            }
        }
        result
    }

    /// Preview wires drawn in the frame, turned back to world.
    pub fn wires(&self, mut wires: Vec<WireModel>) -> Vec<WireModel> {
        let Some(frame) = self.0 else {
            return wires;
        };
        let back = |point: [f32; 3], low: [f32; 3]| {
            frame.to_wcs(DVec3::new(
                point[0] as f64 + low[0] as f64,
                point[1] as f64 + low[1] as f64,
                point[2] as f64 + low[2] as f64,
            ))
        };
        let split = |point: DVec3| {
            let [(x, lx), (y, ly), (z, lz)] = point.to_array().map(WireModel::split_ds);
            ([x, y, z], [lx, ly, lz])
        };
        for wire in &mut wires {
            wire.aabb = WireModel::UNBOUNDED_AABB;
            let geom = wire.geom_mut();
            let (points, low): (Vec<_>, Vec<_>) = geom
                .points
                .as_slice()
                .iter()
                .enumerate()
                .map(|(k, &point)| {
                    split(back(point, geom.points_low.get(k).unwrap_or([0.0; 3])))
                })
                .unzip();
            geom.points = points.into();
            geom.points_low = low.into();
            for vertex in &mut geom.key_vertices {
                *vertex = frame.to_wcs(DVec3::from_array(*vertex)).to_array();
            }
            if let Some(extras) = geom.extras.as_mut() {
                let (tris, low): (Vec<_>, Vec<_>) = extras
                    .fill_tris
                    .iter()
                    .enumerate()
                    .map(|(k, &point)| {
                        let low = extras.fill_tris_low.get(k).copied().unwrap_or([0.0; 3]);
                        split(back(point, low))
                    })
                    .unzip();
                extras.fill_tris = tris;
                extras.fill_tris_low = low;
                for (point, _) in &mut extras.snap_pts {
                    *point = frame.to_wcs(*point);
                }
            }
        }
        wires
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The world points of a curve, along the whole of it.
    fn sampled(entity: &EntityType) -> Vec<DVec3> {
        let curve = crate::entities::curve::entity_curve(entity).expect("a planar curve");
        (0..=40)
            .map(|k| DVec3::from_array(curve.point_at(k as f64 / 40.0)))
            .collect()
    }

    fn downward_arc() -> ArcEnt {
        // On screen: centre (3, 1), radius 10, from 20 to 160 degrees.
        let mut arc = ArcEnt::new();
        arc.common.handle = Handle::new(1);
        arc.normal = Vector3::new(0.0, 0.0, -1.0);
        arc.center = Vector3::new(-3.0, 1.0, -2.0);
        arc.radius = 10.0;
        arc.thickness = 4.0;
        arc.start_angle = 20f64.to_radians();
        arc.end_angle = 160f64.to_radians();
        arc
    }

    /// In world XY too: an arc facing down loses the side that was clicked.
    #[test]
    fn an_arc_facing_down_is_trimmed_where_it_is_seen() {
        let mut line = LineEnt::new();
        line.common.handle = Handle::new(2);
        line.start = Vector3::new(8.0, -50.0, 0.0);
        line.end = Vector3::new(8.0, 50.0, 0.0);
        let frame = ProjectionFrame::default();
        let all = frame.entities_in(vec![EntityType::Arc(downward_arc()), EntityType::Line(line)]);
        let mut cmd = TrimCommand::new(all);
        let click = DVec3::new(3.0 + 10.0 * 0.866_025_403_784, 6.0, 2.0);
        let CmdResult::Edit(DocumentEdit::ReplaceEntity(_, kept)) =
            CadCommand::on_entity_pick(&mut cmd, Handle::new(1), click)
        else {
            panic!("the arc was not trimmed");
        };
        assert_eq!(kept.len(), 1, "{kept:?}");
        for point in sampled(&kept[0]) {
            assert!(point.x < 8.0 + 1e-9, "{point:?} is on the clicked side");
            assert!((point.distance(DVec3::new(3.0, 1.0, 2.0)) - 10.0).abs() < 1e-9);
        }
    }

    /// The circle and line of #5407: a circle on the XZ plane at Y = 400 and
    /// a line at Y = 0 that crosses it as seen from the front.
    fn front_frame() -> ProjectionFrame {
        let mut ucs = document::tables::Ucs::new("*VIEW*");
        ucs.x_axis = Vector3::new(1.0, 0.0, 0.0);
        ucs.y_axis = Vector3::new(0.0, 0.0, 1.0);
        ProjectionFrame::new(UcsXform::from_ucs(&ucs))
    }

    #[test]
    fn a_side_plane_circle_is_trimmed_by_a_line_at_another_depth() {
        let frame = front_frame();
        let mut circle = CircleEnt::new();
        circle.common.handle = Handle::new(1);
        circle.normal = Vector3::new(0.0, 1.0, 0.0);
        // OCS of a +Y normal: X = −world X, Y = world Z, Z = world Y.
        circle.center = Vector3::new(-57.6, 57.95, 400.0);
        circle.radius = 50.05;
        let mut line = LineEnt::new();
        line.common.handle = Handle::new(2);
        line.start = Vector3::new(62.42, 0.0, 115.88);
        line.end = Vector3::new(120.23, 0.0, 54.35);
        let all = frame.entities_in(vec![EntityType::Circle(circle), EntityType::Line(line)]);
        let mut cmd = TrimCommand::new(all);
        cmd.frame = frame;
        // A click on the circle's small cap past the line, made on the
        // working plane (Y = 0), as the host gives it.
        let world_center = DVec3::new(57.6, 400.0, 57.95);
        let click = world_center + DVec3::new(1.0, 0.0, 1.0).normalize() * 50.05;
        let click = DVec3::new(click.x, 0.0, click.z);
        let CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, kept)) =
            CadCommand::on_entity_pick(&mut cmd, Handle::new(1), click)
        else {
            panic!("the circle was not trimmed");
        };
        assert_eq!(handle, Handle::new(1));
        let [EntityType::Arc(arc)] = kept.as_slice() else {
            panic!("expected one arc, got {kept:?}");
        };
        // The arc stays on its own plane, at its own depth.
        let normal = DVec3::new(arc.normal.x, arc.normal.y, arc.normal.z);
        assert!((normal.abs() - DVec3::Y).length() < 1e-9, "{normal:?}");
        assert!((arc.radius - 50.05).abs() < 1e-9);
        let plane = crate::entities::curve::ocs_plane(arc.normal, arc.center.z);
        let center = DVec3::from_array(plane.origin)
            + DVec3::from_array(plane.x_axis) * arc.center.x
            + DVec3::from_array(plane.y_axis) * arc.center.y;
        assert!((center - world_center).length() < 1e-6, "{center:?}");
        // The click's side of the line is gone; the far side of the circle stays.
        let on_arc = |world: DVec3| {
            let local = world - center;
            let (u, v) = (
                local.dot(DVec3::from_array(plane.x_axis)),
                local.dot(DVec3::from_array(plane.y_axis)),
            );
            let angle = norm(v.atan2(u) - arc.start_angle);
            angle <= norm(arc.end_angle - arc.start_angle)
        };
        let clicked = world_center + DVec3::new(1.0, 0.0, 1.0).normalize() * 50.05;
        let far = world_center - DVec3::new(1.0, 0.0, 1.0).normalize() * 50.05;
        assert!(!on_arc(clicked), "{arc:?}");
        assert!(on_arc(far), "{arc:?}");
    }
}
