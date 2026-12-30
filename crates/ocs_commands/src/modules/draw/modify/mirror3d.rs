// 3DMIRROR — any objects across a plane in space.
//
// The plane goes through three points, or is square to an axis of the UCS
// (XY / YZ / ZX) or to a picked direction (Zaxis) and goes through a point.
// `X`, `Y` and `Z` stay the plane through the middle of one selected solid.

use crate::t;
use document::Handle;
use glam::DVec3;

use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, EntityTransform, WorkingPlane};
use crate::scene::model::wire_model::WireModel;
use crate::scene::view::transform::reflected_point;

/// The plane to mirror across: a point on it and its unit normal.
#[derive(Clone, Copy)]
struct MirrorPlane {
    point: DVec3,
    normal: DVec3,
}

impl MirrorPlane {
    fn new(point: DVec3, normal: DVec3) -> Option<Self> {
        let normal = normal.try_normalize()?;
        Some(Self { point, normal })
    }

    fn through(a: DVec3, b: DVec3, c: DVec3) -> Option<Self> {
        let (u, v) = ((b - a).try_normalize()?, (c - a).try_normalize()?);
        let normal = u.cross(v);
        // Three points on one line leave the plane open.
        (normal.length() > 1e-9).then_some(())?;
        Self::new(a, normal)
    }

    /// The line and the direction square to it that MIRROR takes the plane by.
    /// An upright plane gives a line in plan, which is MIRROR itself.
    fn line(&self) -> (DVec3, DVec3, DVec3) {
        let along = DVec3::Z
            .cross(self.normal)
            .try_normalize()
            .unwrap_or(DVec3::X);
        (
            self.point,
            self.point + along,
            self.normal.cross(along).normalize(),
        )
    }
}

#[derive(Clone, Copy)]
enum Step {
    /// The first of three points, or an option.
    First,
    Second(DVec3),
    Third(DVec3, DVec3),
    /// A point on the plane square to this direction.
    On(DVec3),
    /// Zaxis: a point on the plane, then one on the line square to it.
    ZaxisOn,
    ZaxisAlong(DVec3),
    AskErase(MirrorPlane),
}

pub struct Mirror3dCommand {
    handles: Vec<Handle>,
    wire_models: Vec<WireModel>,
    /// Text ghosts with the middle of their box, as in MIRROR.
    text_ghosts: Vec<(WireModel, DVec3)>,
    mirror_text: bool,
    step: Step,
    plane: WorkingPlane,
}

impl Mirror3dCommand {
    pub fn new(
        handles: Vec<Handle>,
        wire_models: Vec<WireModel>,
        text_ghosts: Vec<(WireModel, DVec3)>,
        mirror_text: bool,
    ) -> Self {
        Self {
            handles,
            wire_models,
            text_ghosts,
            mirror_text,
            step: Step::First,
            plane: WorkingPlane::default(),
        }
    }

    /// The plane a point at the current prompt would complete.
    fn completed_by(&self, pt: DVec3) -> Option<MirrorPlane> {
        match self.step {
            Step::Third(a, b) => MirrorPlane::through(a, b, pt),
            Step::On(normal) => MirrorPlane::new(pt, normal),
            Step::ZaxisAlong(on) => MirrorPlane::new(on, pt - on),
            Step::AskErase(plane) => Some(plane),
            Step::First | Step::Second(_) | Step::ZaxisOn => None,
        }
    }

    fn finish(&self, plane: MirrorPlane, erase: bool) -> CmdResult {
        let (p1, p2, working_normal) = plane.line();
        let transform = EntityTransform::Mirror {
            p1,
            p2,
            working_normal,
        };
        CmdResult::Edit(if erase {
            DocumentEdit::TransformSelected(self.handles.clone(), transform)
        } else {
            DocumentEdit::BatchCopy(self.handles.clone(), vec![transform])
        })
    }
}

impl CadCommand for Mirror3dCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "3DMIRROR"
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::First => {
                t!("3DMIRROR  Specify first point on mirror plane or [Zaxis/XY/YZ/ZX/X/Y/Z]:")
            }
            Step::Second(_) => t!("3DMIRROR  Specify second point on mirror plane:"),
            Step::Third(..) => t!("3DMIRROR  Specify third point on mirror plane:"),
            Step::On(_) | Step::ZaxisOn => {
                t!("3DMIRROR  Specify point on mirror plane <0,0,0>:")
            }
            Step::ZaxisAlong(_) => {
                t!("3DMIRROR  Specify point on the Z axis (normal) of mirror plane:")
            }
            Step::AskErase(_) => t!("MIRROR  Erase source objects? [Yes/No] <No>:"),
        }
        .into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::First => [
                ("Zaxis", "ZA"),
                ("XY", "XY"),
                ("YZ", "YZ"),
                ("ZX", "ZX"),
                ("X", "X"),
                ("Y", "Y"),
                ("Z", "Z"),
            ]
            .map(|(label, keyword)| CmdOption::new(label, keyword))
            .to_vec(),
            Step::AskErase(_) => vec![CmdOption::new("Yes", "Y"), CmdOption::new("No", "N")],
            _ => Vec::new(),
        }
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, Step::AskErase(_))
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        // Points that leave the plane open are asked for again.
        self.step = match self.step {
            Step::First => Step::Second(pt),
            Step::Second(first) if first.distance(pt) > 0.0 => Step::Third(first, pt),
            Step::ZaxisOn => Step::ZaxisAlong(pt),
            step => self.completed_by(pt).map_or(step, Step::AskErase),
        };
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::AskErase(plane) => self.finish(plane, false),
            // The origin of the UCS.
            Step::On(_) | Step::ZaxisOn => self.on_point(self.plane.origin),
            _ => CmdResult::Cancel,
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().to_ascii_uppercase();
        match self.step {
            Step::First => {
                self.step = match word.as_str() {
                    "ZA" | "ZAXIS" => Step::ZaxisOn,
                    "XY" => Step::On(self.plane.z),
                    "YZ" => Step::On(self.plane.x),
                    "ZX" | "XZ" => Step::On(self.plane.y),
                    "3" | "3P" | "3POINTS" => Step::First,
                    // Through the middle of the selected solid.
                    "X" | "Y" | "Z" => {
                        return Some(CmdResult::Dispatch(format!("3DMIRROR {word}")));
                    }
                    _ => return None,
                };
                Some(CmdResult::NeedPoint)
            }
            Step::AskErase(plane) => Some(match word.as_str() {
                "Y" | "YES" => self.finish(plane, true),
                "" | "N" | "NO" => self.finish(plane, false),
                _ => CmdResult::NeedPoint,
            }),
            _ => None,
        }
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let line = |points: &[DVec3]| {
            WireModel::solid_f64(
                "rubber_band".into(),
                points.iter().map(|p| p.to_array()).collect(),
                WireModel::CYAN,
                false,
            )
        };
        let mut out = match self.step {
            Step::Second(a) | Step::ZaxisAlong(a) => vec![line(&[a, pt])],
            Step::Third(a, b) => vec![line(&[a, b, pt, a])],
            _ => Vec::new(),
        };
        let Some(plane) = self.completed_by(pt) else {
            return out;
        };
        let (p1, p2, normal) = plane.line();
        out.extend(
            self.wire_models
                .iter()
                .map(|wire| wire.mirrored_in_plane_precise(p1, p2, normal)),
        );
        out.extend(self.text_ghosts.iter().map(|(wire, center)| {
            if self.mirror_text {
                wire.mirrored_in_plane_precise(p1, p2, normal)
            } else {
                wire.translated_precise(reflected_point(*center, p1, p2, normal) - *center)
            }
        }));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command() -> Mirror3dCommand {
        Mirror3dCommand::new(Vec::new(), Vec::new(), Vec::new(), false)
    }

    /// Where the finished command puts `point`.
    fn mirrored(command: &mut Mirror3dCommand, point: DVec3) -> DVec3 {
        let CmdResult::Edit(DocumentEdit::BatchCopy(_, transforms)) = command.on_enter() else {
            panic!("a copy");
        };
        let EntityTransform::Mirror {
            p1,
            p2,
            working_normal,
        } = transforms[0]
        else {
            panic!("a mirror");
        };
        reflected_point(point, p1, p2, working_normal)
    }

    #[test]
    fn three_points_and_the_ucs_planes_give_the_mirror_plane() {
        let point = DVec3::new(3.0, 4.0, 5.0);
        let at = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);

        // The plane z = x.
        let mut sloping = command();
        for corner in [DVec3::ZERO, DVec3::Y, at(1.0, 0.0, 1.0)] {
            sloping.on_point(corner);
        }
        assert!(mirrored(&mut sloping, point).distance(at(5.0, 4.0, 3.0)) < 1e-9);

        // The UCS stands on the world X axis: its Z is the world -Y.
        let ucs = WorkingPlane::new(at(10.0, 20.0, 30.0), DVec3::X, DVec3::Z);
        for (word, want) in [
            ("XY", at(3.0, 36.0, 5.0)),
            ("yz", at(17.0, 4.0, 5.0)),
            ("ZX", at(3.0, 4.0, 55.0)),
        ] {
            let mut square = command();
            square.set_working_plane(ucs);
            square.on_text_input(word);
            // Enter takes the origin of the UCS.
            square.on_enter();
            let got = mirrored(&mut square, point);
            assert!(got.distance(want) < 1e-9, "{word}: {got}");
        }

        let mut normal = command();
        normal.on_text_input("ZA");
        normal.on_point(at(0.0, 0.0, 1.0));
        normal.on_point(at(0.0, 0.0, 9.0));
        assert!(mirrored(&mut normal, point).distance(at(3.0, 4.0, -3.0)) < 1e-9);
    }

    #[test]
    fn a_third_point_on_the_line_is_asked_for_again() {
        let mut command = command();
        for x in [0.0, 1.0, 2.0] {
            command.on_point(DVec3::X * x);
        }
        assert!(matches!(command.step, Step::Third(..)));
        command.on_point(DVec3::Y);
        assert!(matches!(command.step, Step::AskErase(_)));
    }
}
