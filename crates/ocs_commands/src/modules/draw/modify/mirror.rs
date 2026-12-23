// Mirror tool — ribbon definition + interactive command.
//
// Command:  MIRROR (MI)
//   Requires at least one entity selected.
//   Step 1: pick first mirror-line point
//   Step 2: pick second mirror-line point
//   Step 3: "Erase source objects? [Yes/No] <No>"
//           No  → keep the original, add a mirrored copy
//           Yes → flip the original in place (no copy kept)

use crate::t;
use document::Handle;
use glam::DVec3;

use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdResult, EntityTransform, WorkingPlane};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;

pub fn tool() -> ToolDef {
    ToolDef {
        id: "MIRROR",
        label: "Mirror",
        icon: IconKind::Svg(include_bytes!("../../../../../../assets/icons/mirror.svg")),
        event: ModuleEvent::Command("MIRROR".to_string()),
    }
}

enum Step {
    P1,
    P2(DVec3),
    /// Both mirror-line points fixed; waiting on the erase-source answer.
    AskErase {
        p1: DVec3,
        p2: DVec3,
    },
}

pub struct MirrorCommand {
    handles: Vec<Handle>,
    wire_models: Vec<WireModel>,
    /// Text ghosts paired with their bounding-box centre — mirrored per MIRRTEXT
    /// so the preview matches the commit (true glyph mirror on / symmetric
    /// right-reading off).
    text_ghosts: Vec<(WireModel, DVec3)>,
    mirror_text: bool,
    step: Step,
    plane: WorkingPlane,
}

impl MirrorCommand {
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
            step: Step::P1,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for MirrorCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "MIRROR"
    }

    fn prompt(&self) -> String {
        match &self.step {
            Step::P1 => t!(
                "MIRROR  Specify first mirror-line point  [%{count} objects]:",
                count = self.handles.len()
            )
            .into_owned(),
            Step::P2(p1) => {
                let px = crate::entities::prompt_values::length(p1.x);
                let py = crate::entities::prompt_values::length(p1.y);
                t!(
                    "MIRROR  Specify second point  [p1=%{px},%{py}]:",
                    px = px,
                    py = py
                )
                .into_owned()
            }
            Step::AskErase { .. } => {
                t!("MIRROR  Erase source objects? [Yes/No] <No>:").into_owned()
            }
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match &self.step {
            Step::P1 => {
                self.step = Step::P2(pt);
                CmdResult::NeedPoint
            }
            Step::P2(p1) => {
                self.step = Step::AskErase { p1: *p1, p2: pt };
                CmdResult::NeedPoint
            }
            // Second point is fixed; further clicks ignored until the
            // erase-source question is answered via the command line.
            Step::AskErase { .. } => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        // Enter at the erase prompt accepts the default (No → keep source).
        match &self.step {
            Step::AskErase { p1, p2 } => self.finish(*p1, *p2, false),
            _ => CmdResult::Cancel,
        }
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, Step::AskErase { .. })
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        if matches!(self.step, Step::AskErase { .. }) {
            vec![CmdOption::new("Yes", "Y"), CmdOption::new("No", "N")]
        } else {
            Vec::new()
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let Step::AskErase { p1, p2 } = &self.step else {
            return None;
        };
        let (p1, p2) = (*p1, *p2);
        let t = text.trim().to_ascii_lowercase();
        let erase = match t.as_str() {
            "y" | "yes" => true,
            // Empty input (bare Enter) or an explicit No keeps the source.
            "" | "n" | "no" => false,
            // Unrecognised input: re-ask without committing.
            _ => return Some(CmdResult::NeedPoint),
        };
        Some(self.finish(p1, p2, erase))
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        // While picking the second point the ghost tracks the cursor; once it
        // is fixed (erase prompt) the ghost freezes at the chosen axis.
        let (p1, p2) = match &self.step {
            Step::P2(p1) => (*p1, pt),
            Step::AskErase { p1, p2 } => (*p1, *p2),
            _ => return vec![],
        };
        // Mirrored ghosts of all non-text objects (full geometric reflection).
        let mut out: Vec<WireModel> = self
            .wire_models
            .iter()
            .map(|w| w.mirrored_in_plane_precise(p1, p2, self.plane.z))
            .collect();
        // Text ghosts honour MIRRTEXT: on → true glyph mirror (full reflection);
        // off → keep glyphs readable, relocate to the mirror-symmetric position
        // by reflecting the box centre and translating.
        for (w, center) in &self.text_ghosts {
            if self.mirror_text {
                out.push(w.mirrored_in_plane_precise(p1, p2, self.plane.z));
            } else {
                let reflected =
                    crate::scene::view::transform::reflected_point(*center, p1, p2, self.plane.z);
                out.push(w.translated_precise(reflected - *center));
            }
        }
        // Mirror-axis line (rubber-band).
        out.push(WireModel::solid_f64(
            "rubber_band".into(),
            vec![p1.to_array(), p2.to_array()],
            WireModel::CYAN,
            false,
        ));
        out
    }
}

impl MirrorCommand {
    /// Commit the mirror. `erase` true flips the originals in place; false
    /// keeps them and adds a mirrored copy. Either way the command ends.
    fn finish(&self, p1: DVec3, p2: DVec3, erase: bool) -> CmdResult {
        let xform = EntityTransform::Mirror {
            p1,
            p2,
            working_normal: self.plane.z,
        };
        if erase {
            CmdResult::Edit(DocumentEdit::TransformSelected(self.handles.clone(), xform))
        } else {
            CmdResult::Edit(DocumentEdit::BatchCopy(self.handles.clone(), vec![xform]))
        }
    }
}

#[cfg(test)]
#[path = "mirror_prompt_units_tests.rs"]
mod mirror_prompt_units_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_at_survey_coordinates_tracks_and_locks_a_short_axis() {
        let base = DVec3::new(6_517_636.9466, 6_568_363.2197, 0.0);
        let end = base + DVec3::new(0.16, 0.12, 0.0);
        let start = base + DVec3::X;
        let wire = WireModel::solid_f64(
            "line".into(),
            vec![start.to_array(), (start + DVec3::Y).to_array()],
            WireModel::CYAN,
            false,
        );
        for mirror_text in [false, true] {
            let mut cmd = MirrorCommand::new(
                vec![],
                vec![wire.clone()],
                vec![(wire.clone(), start)],
                mirror_text,
            );
            cmd.on_point(base);
            let check = |wires: &[WireModel], sign: f64| {
                let expected = base + DVec3::new(0.28, sign * 0.96, 0.0);
                let reflected_y = DVec3::new(sign * 0.96, -0.28, 0.0);
                let text_y = if mirror_text { reflected_y } else { DVec3::Y };
                for (wire, step) in wires.iter().zip([reflected_y, text_y]) {
                    assert!(wire.point_world(0, 2.0).distance(expected) < 1e-6);
                    assert!(wire.point_world(1, 2.0).distance(expected + step) < 1e-6);
                }
                let axis = &wires[2];
                let tip = base + DVec3::new(0.16, sign * 0.12, 0.0);
                assert!(axis.point_world(0, 2.0).distance(base) < 1e-6);
                assert!(axis.point_world(1, 2.0).distance(tip) < 1e-6);
            };
            check(
                &cmd.on_preview_wires(base + DVec3::new(0.16, -0.12, 0.0)),
                -1.0,
            );
            check(&cmd.on_preview_wires(end), 1.0);
            cmd.on_point(end);
            check(&cmd.on_preview_wires(base - DVec3::Y), 1.0);
        }
    }
}
