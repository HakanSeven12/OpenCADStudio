// Move tool — ribbon definition + interactive command.
//
// Command:  MOVE (M)
//   Requires at least one entity selected before starting.
//   Step 1: pick base point, or D = type the displacement vector directly
//   Step 2: pick destination → translates all selected entities by (dest - base);
//           Enter uses the base point as the displacement (commercial solutions).

use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult, EntityTransform};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;
use crate::command::result::{DocumentEdit, HostRequest};

// ── Ribbon definition ──────────────────────────────────────────────────────

pub fn tool() -> ToolDef {
    ToolDef {
        id: "MOVE",
        label: "Move",
        icon: IconKind::Svg(include_bytes!("../../../../../../assets/icons/move.svg")),
        event: ModuleEvent::Command("MOVE".to_string()),
    }
}

// ── Command implementation ─────────────────────────────────────────────────

enum Step {
    Base,
    Target(DVec3),
    /// Displacement option: the next point / typed coordinate is the vector.
    Displacement,
}

pub struct MoveCommand {
    handles: Vec<Handle>,
    wire_models: Vec<WireModel>,
    step: Step,
    /// Dragged with the right button: the destination opens the drop menu.
    ask_on_drop: bool,
}

impl MoveCommand {
    pub fn new(handles: Vec<Handle>, wire_models: Vec<WireModel>) -> Self {
        Self {
            handles,
            wire_models,
            step: Step::Base,
            ask_on_drop: false,
        }
    }
}

impl CadCommand for MoveCommand {
    fn name(&self) -> &'static str {
        "MOVE"
    }

    fn prompt(&self) -> String {
        match &self.step {
            Step::Base => crate::tr!("command-move", "base", count = (self.handles.len() as i64),),
            Step::Target(base) => crate::tr!(
                "command-move",
                "target",
                x = crate::entities::prompt_values::length(base.x),
                y = crate::entities::prompt_values::length(base.y),
            ),
            Step::Displacement => crate::tr!("command-move", "displacement"),
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        match self.step {
            Step::Base => vec![CmdOption::new("Displacement", "D")],
            Step::Target(_) => vec![CmdOption::enter("Use first point as displacement")],
            Step::Displacement => Vec::new(),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match &self.step {
            Step::Base => {
                self.step = Step::Target(pt);
                CmdResult::NeedPoint
            }
            Step::Target(base) if self.ask_on_drop => CmdResult::Request(HostRequest::DropMenu {
                handles: self.handles.clone(),
                base: *base,
                dest: pt,
            }),
            Step::Target(base) => {
                let delta = pt - *base;
                CmdResult::Edit(DocumentEdit::TransformSelected(
                    self.handles.clone(),
                    EntityTransform::Translate(delta),
                ))
            }
            // The point (typically typed as `dx,dy`) is the displacement itself.
            Step::Displacement => {
                CmdResult::Edit(DocumentEdit::TransformSelected(self.handles.clone(), EntityTransform::Translate(pt)))
            }
        }
    }

    fn ask_on_drop(&mut self) -> bool {
        self.ask_on_drop = true;
        true
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, Step::Base)
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, Step::Base)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        match (&self.step, text.trim().to_uppercase().as_str()) {
            (Step::Base, "D" | "DISPLACEMENT") => {
                self.step = Step::Displacement;
                Some(CmdResult::NeedPoint)
            }
            _ => None,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            // Commercial solutions: Enter at the second point uses the base point as the
            // displacement from the origin.
            Step::Target(base) => {
                CmdResult::Edit(DocumentEdit::TransformSelected(self.handles.clone(), EntityTransform::Translate(base)))
            }
            _ => CmdResult::Cancel,
        }
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let Step::Target(base) = &self.step else {
            return vec![];
        };
        translation_preview(&self.wire_models, *base, pt, &[pt - *base])
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for MoveCommand {
    fn takes_displacement(&self) -> bool {
        matches!(self.step, Step::Displacement)
    }
    fn first_point_as_displacement(&self) -> Option<DVec3> {
        match self.step {
            Step::Target(base) if !self.ask_on_drop => Some(base),
            _ => None,
        }
    }
}

/// MOVE and COPY share one guide, even when COPY previews several placements.
/// Rounding its endpoints to f32 can erase a short drag at survey coordinates.
pub(super) fn translation_preview(
    wires: &[WireModel],
    base: DVec3,
    cursor: DVec3,
    offsets: &[DVec3],
) -> Vec<WireModel> {
    let mut out = Vec::with_capacity(wires.len() * offsets.len() + 1);
    for &offset in offsets {
        out.extend(wires.iter().map(|wire| wire.translated_precise(offset)));
    }
    out.push(WireModel::solid_f64(
        "rubber_band".into(),
        vec![base.to_array(), cursor.to_array()],
        WireModel::CYAN,
        false,
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keywords(cmd: &MoveCommand) -> Vec<String> {
        cmd.options().into_iter().map(|o| o.keyword).collect()
    }

    #[test]
    fn move_and_copy_keep_the_guide_and_object_together_at_survey_coordinates() {
        use crate::modules::draw::modify::copy::CopyCommand;

        let base = DVec3::new(6_517_636.1566, 6_568_363.8997, 0.0);
        let end = base + DVec3::new(0.8, 0.15, 0.0);
        let wire = WireModel::solid_f64(
            "line".into(),
            vec![base.to_array(), end.to_array()],
            WireModel::WHITE,
            false,
        );
        let handles = vec![Handle::new(1)];
        let mut commands: [Box<dyn CadCommand>; 2] = [
            Box::new(MoveCommand::new(handles.clone(), vec![wire.clone()])),
            Box::new(CopyCommand::new(handles, vec![wire])),
        ];
        for cmd in &mut commands {
            cmd.on_point(base);
            for delta in [
                DVec3::new(0.16, 0.12, 0.0),
                DVec3::new(-0.16, -0.12, 0.0),
                DVec3::new(123_456.123, -98_765.456, 0.25),
            ] {
                let cursor = base + delta;
                let preview = cmd.on_preview_wires(cursor);
                assert_eq!(preview.len(), 2);
                let guide = &preview[1];
                assert_eq!(guide.name.as_str(), "rubber_band");
                assert!(guide.point_world(0, 1.0).distance(base) < 1e-7);
                assert!(guide.point_world(1, 1.0).distance(cursor) < 1e-7);
                assert!(preview[0].point_world(0, 1.0).distance(cursor) < 1e-7);
                assert!(preview[0].point_world(1, 1.0).distance(end + delta) < 1e-7);
            }
        }
    }

    #[test]
    fn displacement_option_translates_by_vector() {
        let mut cmd = MoveCommand::new(vec![Handle::new(1)], vec![]);
        assert_eq!(keywords(&cmd), ["D"]);
        assert!(matches!(cmd.on_text_input("D"), Some(CmdResult::NeedPoint)));
        assert!(keywords(&cmd).is_empty());
        match cmd.on_point(DVec3::new(3.0, 4.0, 0.0)) {
            CmdResult::Edit(DocumentEdit::TransformSelected(handles, EntityTransform::Translate(d))) => {
                assert_eq!(handles, vec![Handle::new(1)]);
                assert_eq!(d, DVec3::new(3.0, 4.0, 0.0));
            }
            _ => panic!("expected a translation"),
        }
    }

    #[test]
    fn enter_at_second_point_uses_base_as_displacement() {
        let mut cmd = MoveCommand::new(vec![Handle::new(1)], vec![]);
        cmd.on_point(DVec3::new(5.0, -2.0, 0.0));
        assert_eq!(
            keywords(&cmd),
            [""],
            "Enter is the only option at the second point"
        );
        match cmd.on_enter() {
            CmdResult::Edit(DocumentEdit::TransformSelected(_, EntityTransform::Translate(d))) => {
                assert_eq!(d, DVec3::new(5.0, -2.0, 0.0));
            }
            _ => panic!("expected a translation by the base point"),
        }
    }
}

#[cfg(test)]
#[path = "translate_prompt_units_tests.rs"]
mod translate_prompt_units_tests;
