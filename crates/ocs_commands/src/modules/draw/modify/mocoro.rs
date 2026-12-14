// MOCORO — move, copy, rotate and scale a selection in one command.
//
// Command:  MOCORO
//   Requires at least one entity selected before starting.
//   Step 1: pick the base point.
//   Step 2: a repeating prompt. A pick moves the selection (Move mode) or
//           leaves a copy there (Copy mode). Rotate and Scale turn or scale
//           the selection about the base point, then return to this prompt.
//           Base picks a new base point; Undo takes back the last step;
//           Enter or eXit ends the command.
//
//   Each step is a separate change while the command runs, so Undo inside
//   the command takes back one step. The steps share the command's run, so
//   one UNDO after the command takes them all back.

use document::Handle;
use glam::DVec3;

use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, EntityTransform, WorkingPlane};
use crate::scene::model::wire_model::WireModel;
use crate::t;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Move,
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// The first base point.
    Base,
    /// The repeating prompt: a pick moves or copies from `base`.
    Target,
    /// Rotate: an angle about the base point.
    Angle,
    /// Scale: a factor about the base point.
    Factor,
    /// Base: a new base point.
    NewBase,
}

/// What the command's own Undo puts back.
struct Snapshot {
    base: DVec3,
    wire_models: Vec<WireModel>,
    /// The step changed the drawing, so Undo also takes back one document
    /// change. A new base point changes nothing in the drawing.
    edited: bool,
}

pub struct MocoroCommand {
    handles: Vec<Handle>,
    /// The selection where it is now: each move, turn and scale is applied
    /// here too, so the preview starts from the current place.
    wire_models: Vec<WireModel>,
    step: Step,
    mode: Mode,
    base: DVec3,
    plane: WorkingPlane,
    undo: Vec<Snapshot>,
}

impl MocoroCommand {
    pub fn new(handles: Vec<Handle>, wire_models: Vec<WireModel>) -> Self {
        Self {
            handles,
            wire_models,
            step: Step::Base,
            mode: Mode::Move,
            base: DVec3::ZERO,
            plane: WorkingPlane::default(),
            undo: Vec::new(),
        }
    }

    fn snapshot(&mut self, edited: bool) {
        self.undo.push(Snapshot {
            base: self.base,
            wire_models: self.wire_models.clone(),
            edited,
        });
    }

    /// Move or turn or scale the selection and stay in the command.
    fn transform(&mut self, transform: EntityTransform) -> CmdResult {
        self.snapshot(true);
        self.wire_models = self
            .wire_models
            .iter()
            .map(|wire| moved(wire, &transform))
            .collect();
        if let EntityTransform::Translate(delta) = transform {
            self.base += delta;
        }
        self.step = Step::Target;
        CmdResult::Edit(DocumentEdit::TransformSelectedContinue(
            self.handles.clone(),
            transform,
        ))
    }

    fn on_target(&mut self, pt: DVec3) -> CmdResult {
        let delta = pt - self.base;
        match self.mode {
            Mode::Move => self.transform(EntityTransform::Translate(delta)),
            // The copy stays at `pt`; the selection and the base point stay
            // where they are, as in COPY.
            Mode::Copy => {
                self.snapshot(true);
                CmdResult::Edit(DocumentEdit::CopySelected(
                    self.handles.clone(),
                    EntityTransform::Translate(delta),
                ))
            }
        }
    }

    fn rotate(&mut self, angle_rad: f64) -> CmdResult {
        self.transform(EntityTransform::Rotate {
            center: self.base,
            axis: self.plane.z,
            angle_rad,
        })
    }

    fn scale(&mut self, factor: f64) -> CmdResult {
        if !(factor.is_finite() && factor > 0.0) {
            return CmdResult::NeedPoint;
        }
        self.transform(EntityTransform::Scale {
            center: self.base,
            factor,
        })
    }

    fn undo_step(&mut self) -> CmdResult {
        let Some(snapshot) = self.undo.pop() else {
            return CmdResult::NeedPoint;
        };
        self.base = snapshot.base;
        self.wire_models = snapshot.wire_models;
        self.step = Step::Target;
        if snapshot.edited {
            CmdResult::UndoDocument
        } else {
            CmdResult::NeedPoint
        }
    }

    fn base_text(&self) -> (String, String) {
        (
            crate::entities::prompt_values::length(self.base.x),
            crate::entities::prompt_values::length(self.base.y),
        )
    }
}

/// The preview ghost of `wire` after `transform` (named `preview_…`, cyan).
fn ghost(wire: &WireModel, transform: &EntityTransform) -> WireModel {
    match *transform {
        EntityTransform::Translate(delta) => wire.translated(delta.as_vec3()),
        EntityTransform::Rotate {
            center,
            axis,
            angle_rad,
        } => wire.rotated_about_axis(center, axis, angle_rad),
        EntityTransform::Scale { center, factor } => wire.scaled_precise(center, factor),
        // MOCORO makes only the three transforms above.
        _ => wire.clone(),
    }
}

/// `wire` after `transform`, as the selection is now. The preview helpers
/// rename and recolour what they return; the stored wire keeps its own name
/// and colour, so the next ghost is named once, not `preview_preview_…`.
fn moved(wire: &WireModel, transform: &EntityTransform) -> WireModel {
    let mut out = ghost(wire, transform);
    out.name = wire.name.clone();
    out.color = wire.color;
    out.selected = wire.selected;
    out
}

impl CadCommand for MocoroCommand {
    fn name(&self) -> &'static str {
        "MOCORO"
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn prompt(&self) -> String {
        let (x, y) = self.base_text();
        match self.step {
            Step::Base => crate::tr!(
                "command-mocoro",
                "base",
                count = (self.handles.len() as i64),
            ),
            Step::Target => {
                let mode = match self.mode {
                    Mode::Move => t!("Move"),
                    Mode::Copy => t!("Copy"),
                };
                crate::tr!(
                    "command-mocoro",
                    "target",
                    mode = mode.into_owned(),
                    x = x,
                    y = y,
                )
            }
            Step::Angle => crate::tr!("command-mocoro", "angle"),
            Step::Factor => crate::tr!("command-mocoro", "factor"),
            Step::NewBase => crate::tr!("command-mocoro", "new-base"),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.step != Step::Target {
            return Vec::new();
        }
        let mut options = vec![
            CmdOption::new(t!("Move").as_ref(), "M"),
            CmdOption::new(t!("Copy").as_ref(), "C"),
            CmdOption::new(t!("Rotate").as_ref(), "R"),
            CmdOption::new(t!("Scale").as_ref(), "S"),
            CmdOption::new(t!("Base").as_ref(), "B"),
        ];
        if !self.undo.is_empty() {
            options.push(CmdOption::new(t!("Undo").as_ref(), "U"));
        }
        options.push(CmdOption::new(t!("eXit").as_ref(), "X"));
        options
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::Base => {
                self.base = pt;
                self.step = Step::Target;
                CmdResult::NeedPoint
            }
            Step::Target => self.on_target(pt),
            Step::Angle => match self.plane.angle(self.base, pt) {
                Some(angle) => self.rotate(angle),
                None => CmdResult::NeedPoint,
            },
            Step::Factor => self.scale(self.base.distance(pt)),
            Step::NewBase => {
                self.snapshot(false);
                self.base = pt;
                self.step = Step::Target;
                CmdResult::NeedPoint
            }
        }
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, Step::Target | Step::Angle | Step::Factor)
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.step == Step::Target
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim();
        match self.step {
            Step::Target => {
                let next = match text.to_ascii_uppercase().as_str() {
                    "M" | "MOVE" => {
                        self.mode = Mode::Move;
                        Step::Target
                    }
                    "C" | "COPY" => {
                        self.mode = Mode::Copy;
                        Step::Target
                    }
                    "R" | "ROTATE" => Step::Angle,
                    "S" | "SCALE" => Step::Factor,
                    "B" | "BASE" => Step::NewBase,
                    "U" | "UNDO" if !self.undo.is_empty() => return Some(self.undo_step()),
                    "X" | "EXIT" => return Some(CmdResult::Done),
                    _ => return None,
                };
                self.step = next;
                Some(CmdResult::NeedPoint)
            }
            Step::Angle => {
                let angle = crate::entities::common::parse_typed_angle(text)?;
                Some(self.rotate(angle))
            }
            Step::Factor => {
                let factor = crate::entities::entry::parse_entry(
                    text,
                    crate::entities::entry::EntryKind::Scalar,
                )
                .ok()?;
                (factor > 0.0).then(|| self.scale(factor))
            }
            Step::Base | Step::NewBase => None,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            // Enter at an option's prompt goes back to the repeating prompt.
            Step::Angle | Step::Factor | Step::NewBase => {
                self.step = Step::Target;
                CmdResult::NeedPoint
            }
            Step::Target => CmdResult::Done,
            Step::Base => CmdResult::Cancel,
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        (self.step == Step::Target && !self.undo.is_empty()).then(|| self.undo_step())
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let transform = match self.step {
            Step::Target => EntityTransform::Translate(pt - self.base),
            Step::Angle => match self.plane.angle(self.base, pt) {
                Some(angle_rad) => EntityTransform::Rotate {
                    center: self.base,
                    axis: self.plane.z,
                    angle_rad,
                },
                None => return Vec::new(),
            },
            Step::Factor => {
                let factor = self.base.distance(pt);
                if factor <= f64::EPSILON {
                    return Vec::new();
                }
                EntityTransform::Scale {
                    center: self.base,
                    factor,
                }
            }
            Step::Base | Step::NewBase => return Vec::new(),
        };
        let mut out: Vec<WireModel> = self
            .wire_models
            .iter()
            .map(|wire| ghost(wire, &transform))
            .collect();
        out.push(WireModel::solid_f64(
            "rubber_band".into(),
            vec![self.base.to_array(), pt.to_array()],
            WireModel::CYAN,
            false,
        ));
        out
    }

    fn tangent_input(&self) -> Option<&dyn crate::command::TangentInput> {
        Some(self)
    }

    fn tangent_input_mut(&mut self) -> Option<&mut dyn crate::command::TangentInput> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for MocoroCommand {
    fn point_rejection(&self) -> Option<String> {
        match self.step {
            Step::Angle => Some(
                t!("Requires valid numeric angle, second point, or option keyword.").into_owned(),
            ),
            Step::Factor => {
                Some(t!("Requires numeric distance, second point, or option keyword.").into_owned())
            }
            _ => None,
        }
    }

    /// Every step measures from the base point, so Ortho, Polar and a typed
    /// distance run from there, not from the point just picked (an angle
    /// or factor pick, or the place of a copy).
    fn resolved_anchor(&self) -> Option<DVec3> {
        match self.step {
            Step::Target | Step::Angle | Step::Factor => Some(self.base),
            Step::Base | Step::NewBase => None,
        }
    }
}

impl crate::command::TangentInput for MocoroCommand {
    /// Picks go through here so the host can take [`Self::resolved_anchor`].
    fn on_point_with_tangent(
        &mut self,
        pt: DVec3,
        _tangent: Option<crate::command::TangentObject>,
    ) -> Option<CmdResult> {
        Some(self.on_point(pt))
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["MOCORO"] }); // MocoroCommand

#[cfg(test)]
#[path = "mocoro_tests.rs"]
mod mocoro_tests;
