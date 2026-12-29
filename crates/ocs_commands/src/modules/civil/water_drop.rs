//! WATERDROP: the path water takes down a TIN surface from each picked
//! point, drawn as a 3D polyline.

use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdResult, InputKind};
use document::entities::Polyline3D;
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;

pub struct WaterDropCommand {
    surfaces: Vec<ocs_tin::Tin>,
}

impl WaterDropCommand {
    pub fn new(document: &document::Document) -> Self {
        let surfaces = super::quick_profile::surfaces(document).into_iter().map(|(_, _, tin)| crate::entities::civil::engine_tin_of(&tin)).collect();
        WaterDropCommand { surfaces }
    }

    /// `false` when the drawing has no surface to run water down.
    pub fn has_surfaces(&self) -> bool {
        !self.surfaces.is_empty()
    }

    /// The water's path from `p` on the first surface under it.
    fn path(&self, p: DVec3) -> Option<Vec<Vector3>> {
        let start = ocs_tin::Vector2::new(p.x, p.y);
        let path = self.surfaces.iter().map(|s| s.water_drop(start)).find(|path| !path.is_empty())?;
        Some(path.into_iter().map(crate::entities::civil::drawing_point).collect())
    }
}

impl CadCommand for WaterDropCommand {
    fn name(&self) -> &'static str {
        "WATERDROP"
    }

    fn prompt(&self) -> String {
        crate::tr!("water-drop", "start")
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.path(pt) {
            Some(path) if path.len() >= 2 => CmdResult::Edit(DocumentEdit::CommitEntity(EntityType::Polyline3D(Box::new(Polyline3D::from_points(path))))),
            Some(_) => CmdResult::ReportError(crate::tr!("water-drop", "no-run")),
            None => CmdResult::ReportError(crate::tr!("water-drop", "off-surface")),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Done
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["WATERDROP"] });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_runs_down_a_tilted_surface_to_its_edge() {
        let mut tin = ocs_tin::Tin::default();
        for (x, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)] {
            tin.vertices.push(ocs_tin::Vector3::new(x, y, x * 0.5));
        }
        tin.triangles = vec![[0, 1, 2], [0, 2, 3]];
        tin.drawn = vec![true, true];
        let mut c = WaterDropCommand { surfaces: vec![tin] };
        let CmdResult::Edit(DocumentEdit::CommitEntity(EntityType::Polyline3D(p))) = c.on_point(DVec3::new(6.0, 3.0, 0.0)) else { panic!("a path") };
        let end = p.vertices.last().unwrap().position;
        assert!(end.x.abs() < 1e-9 && (end.y - 3.0).abs() < 1e-9 && end.z.abs() < 1e-9, "{end:?}");
        assert!(matches!(c.on_point(DVec3::new(20.0, 3.0, 0.0)), CmdResult::ReportError(_)));
    }
}
