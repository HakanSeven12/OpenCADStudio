//! SURFACESMOOTH, SURFACESIMPLIFY and SURFACEWATERSHEDS: a point picked on
//! a surface names it. Smoothing and simplifying ask their value and hand
//! the surface back for the application to add the result as a new
//! surface; watersheds draws each watershed's outline as a closed 3D
//! polyline.

use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdResult, InputKind};
use document::entities::Polyline3D;
use document::{EntityType, Handle};
use glam::DVec3;

/// What a smooth or simplify answers: `_SURFACEDERIVE <S|P> <handle> <value>`.
pub const DERIVE: &str = "_SURFACEDERIVE";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Smooth,
    Simplify,
    Watersheds,
}

impl Kind {
    pub fn of(command: &str) -> Option<Kind> {
        Some(match command {
            "SURFACESMOOTH" => Kind::Smooth,
            "SURFACESIMPLIFY" => Kind::Simplify,
            "SURFACEWATERSHEDS" => Kind::Watersheds,
            _ => return None,
        })
    }

    /// The value Enter takes: smoothing passes, or the simplifying
    /// tolerance in drawing units.
    fn default_value(self) -> f64 {
        match self {
            Kind::Smooth => 3.0,
            _ => 0.1,
        }
    }
}

pub struct SurfaceToolCommand {
    kind: Kind,
    surfaces: Vec<(Handle, ocs_tin::Tin)>,
    picked: Option<usize>,
}

impl SurfaceToolCommand {
    pub fn new(kind: Kind, document: &document::Document) -> Self {
        let surfaces = super::quick_profile::surfaces(document).into_iter().map(|(h, _, tin)| (h, crate::entities::civil::engine_tin_of(&tin))).collect();
        SurfaceToolCommand { kind, surfaces, picked: None }
    }

    /// `false` when the drawing has no surface to work on.
    pub fn has_surfaces(&self) -> bool {
        !self.surfaces.is_empty()
    }

    /// The outlines of `tin`'s watersheds, one closed polyline per loop.
    fn watersheds(tin: &ocs_tin::Tin) -> Vec<EntityType> {
        let mut out = Vec::new();
        for shed in tin.watersheds() {
            let mut part = tin.clone();
            part.drawn = vec![false; tin.triangles.len()];
            for t in shed.triangles {
                part.drawn[t] = true;
            }
            for mut ring in part.boundary() {
                if ring.len() > 2 && ring.first() == ring.last() {
                    ring.pop();
                }
                if ring.len() < 3 {
                    continue;
                }
                let mut p = Polyline3D::from_points(ring.into_iter().map(crate::entities::civil::drawing_point).collect());
                p.close();
                out.push(EntityType::Polyline3D(p));
            }
        }
        out
    }

    fn take(&mut self, value: f64) -> CmdResult {
        let (Some(k), true) = (self.picked, value.is_finite() && value > 0.0) else {
            return CmdResult::ReportError(crate::tr!("surface-tools", "bad-value"));
        };
        let (letter, value) = match self.kind {
            Kind::Smooth => ("S", value.round().clamp(1.0, 100.0)),
            _ => ("P", value),
        };
        CmdResult::Dispatch(format!("{DERIVE} {letter} {:X} {value}", self.surfaces[k].0.value()))
    }
}

impl CadCommand for SurfaceToolCommand {
    fn name(&self) -> &'static str {
        match self.kind {
            Kind::Smooth => "SURFACESMOOTH",
            Kind::Simplify => "SURFACESIMPLIFY",
            Kind::Watersheds => "SURFACEWATERSHEDS",
        }
    }

    fn prompt(&self) -> String {
        match (self.picked, self.kind) {
            (None, _) => crate::tr!("surface-tools", "pick"),
            (Some(_), Kind::Smooth) => crate::tr!("surface-tools", "passes"),
            (Some(_), _) => crate::tr!("surface-tools", "tolerance"),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.picked {
            None => InputKind::Point,
            Some(_) => InputKind::SingleToken,
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.picked.is_some() {
            return CmdResult::NeedPoint;
        }
        let Some(k) = self.surfaces.iter().position(|(_, s)| s.elevations().at(pt.x, pt.y).is_some()) else {
            return CmdResult::ReportError(crate::tr!("surface-tools", "off-surface"));
        };
        if self.kind == Kind::Watersheds {
            let outlines = Self::watersheds(&self.surfaces[k].1);
            if outlines.is_empty() {
                return CmdResult::ReportError(crate::tr!("surface-tools", "no-watersheds"));
            }
            return CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(outlines));
        }
        self.picked = Some(k);
        CmdResult::NeedPoint
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        self.picked?;
        Some(match text.trim().parse::<f64>() {
            Ok(v) => self.take(v),
            Err(_) => CmdResult::ReportError(crate::tr!("surface-tools", "bad-value")),
        })
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.picked {
            Some(_) => self.take(self.kind.default_value()),
            None => CmdResult::Cancel,
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["SURFACESMOOTH", "SURFACESIMPLIFY", "SURFACEWATERSHEDS"] });

#[cfg(test)]
mod tests {
    use super::*;

    fn bowls() -> ocs_tin::Tin {
        let n = 8;
        let mut tin = ocs_tin::Tin::default();
        for i in 0..=n {
            for j in 0..=n {
                let (x, y) = (i as f64, j as f64);
                tin.vertices.push(ocs_tin::Vector3::new(x, y, ((x - 2.0).powi(2) + (y - 4.0).powi(2)).min((x - 6.0).powi(2) + (y - 4.0).powi(2))));
            }
        }
        let id = |i: usize, j: usize| i * (n + 1) + j;
        for i in 0..n {
            for j in 0..n {
                tin.triangles.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
                tin.triangles.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
            }
        }
        tin.drawn = vec![true; tin.triangles.len()];
        tin
    }

    #[test]
    fn watersheds_are_drawn_as_closed_outlines() {
        let mut c = SurfaceToolCommand { kind: Kind::Watersheds, surfaces: vec![(Handle::new(0x2A), bowls())], picked: None };
        let CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(outlines)) = c.on_point(DVec3::new(3.0, 3.0, 0.0)) else { panic!("outlines") };
        assert!(outlines.len() >= 2, "{}", outlines.len());
        assert!(outlines.iter().all(|e| matches!(e, EntityType::Polyline3D(p) if p.is_closed())));
    }

    #[test]
    fn smoothing_hands_back_the_surface_and_its_passes() {
        let mut c = SurfaceToolCommand { kind: Kind::Smooth, surfaces: vec![(Handle::new(0x2A), bowls())], picked: None };
        assert!(matches!(c.on_point(DVec3::new(30.0, 3.0, 0.0)), CmdResult::ReportError(_)));
        assert!(matches!(c.on_point(DVec3::new(3.0, 3.0, 0.0)), CmdResult::NeedPoint));
        assert!(matches!(c.on_text_input("x"), Some(CmdResult::ReportError(_))));
        let Some(CmdResult::Dispatch(line)) = c.on_text_input("4") else { panic!("a dispatch") };
        assert_eq!(line, format!("{DERIVE} S 2A 4"));
    }
}
