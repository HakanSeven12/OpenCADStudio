use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, ShellFaceAction};
use crate::command::result::DocumentEdit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShellStep {
    SelectSolid,
    RemoveFaces,
    AddFaces,
    Distance,
}

pub struct ShellCommand {
    step: ShellStep,
    target: Option<Handle>,
    actions: Vec<ShellFaceAction>,
    default_distance: f64,
    /// The object about to be picked is no solid.
    not_a_solid: bool,
}

impl ShellCommand {
    pub fn direct(target: Option<Handle>) -> Self {
        Self {
            step: if target.is_some() {
                ShellStep::RemoveFaces
            } else {
                ShellStep::SelectSolid
            },
            target,
            actions: Vec::new(),
            default_distance: 1.0,
            not_a_solid: false,
        }
    }

    fn finish(&mut self, distance: f64) -> CmdResult {
        let Some(handle) = self.target else {
            return CmdResult::Cancel;
        };
        CmdResult::Edit(DocumentEdit::SolidShell {
            handle,
            actions: std::mem::take(&mut self.actions),
            distance,
        })
    }

    fn undo_face_action(&mut self) -> CmdResult {
        self.actions.pop();
        CmdResult::NeedPoint
    }

    fn face_options(add: bool) -> Vec<CmdOption> {
        if add {
            vec![
                CmdOption::new("Undo", "UNDO"),
                CmdOption::new("Remove", "REMOVE"),
                CmdOption::new("ALL", "ALL"),
            ]
        } else {
            vec![
                CmdOption::new("Undo", "UNDO"),
                CmdOption::new("Add", "ADD"),
                CmdOption::new("ALL", "ALL"),
            ]
        }
    }
}

impl CadCommand for ShellCommand {
    fn name(&self) -> &'static str {
        "SHELL"
    }

    fn prompt(&self) -> String {
        match self.step {
            ShellStep::SelectSolid => crate::t!("Select a 3D solid:").into_owned(),
            ShellStep::RemoveFaces => {
                crate::t!("Select faces to remove [Undo/Add/ALL] <done>:").into_owned()
            }
            ShellStep::AddFaces => {
                crate::t!("Select faces to add [Undo/Remove/ALL] <done>:").into_owned()
            }
            ShellStep::Distance => crate::tf!(
                "Specify the shell offset distance <{}>:",
                crate::entities::prompt_values::length(self.default_distance)
            )
            .into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            ShellStep::RemoveFaces => Self::face_options(false),
            ShellStep::AddFaces => Self::face_options(true),
            _ => Vec::new(),
        }
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(
            self.step,
            ShellStep::SelectSolid | ShellStep::RemoveFaces | ShellStep::AddFaces
        )
    }

    fn on_entity_pick(&mut self, handle: Handle, point: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        match self.step {
            ShellStep::SelectSolid => {
                if std::mem::take(&mut self.not_a_solid) {
                    return CmdResult::ReportError(crate::t!("Select a 3D solid.").into_owned());
                }
                self.target = Some(handle);
                self.step = ShellStep::RemoveFaces;
            }
            ShellStep::RemoveFaces if self.target == Some(handle) => {
                self.actions.push(ShellFaceAction::Remove(point));
            }
            ShellStep::AddFaces if self.target == Some(handle) => {
                self.actions.push(ShellFaceAction::Add(point));
            }
            ShellStep::RemoveFaces | ShellStep::AddFaces => {
                return CmdResult::ReportError(crate::t!("Select a face of the same solid.").into_owned());
            }
            ShellStep::Distance => {}
        }
        CmdResult::NeedPoint
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let value = text.trim();
        let keyword = value.to_ascii_uppercase();
        let result = match self.step {
            ShellStep::RemoveFaces => match keyword.as_str() {
                "U" | "UNDO" => return Some(self.undo_face_action()),
                "A" | "ADD" => {
                    self.step = ShellStep::AddFaces;
                    CmdResult::NeedPoint
                }
                "ALL" => {
                    self.actions.push(ShellFaceAction::RemoveAll);
                    CmdResult::NeedPoint
                }
                _ => return Some(CmdResult::NeedPoint),
            },
            ShellStep::AddFaces => match keyword.as_str() {
                "U" | "UNDO" => return Some(self.undo_face_action()),
                "R" | "REMOVE" => {
                    self.step = ShellStep::RemoveFaces;
                    CmdResult::NeedPoint
                }
                "ALL" => {
                    self.actions.push(ShellFaceAction::AddAll);
                    CmdResult::NeedPoint
                }
                _ => return Some(CmdResult::NeedPoint),
            },
            ShellStep::Distance => {
                let Some(distance) = crate::entities::common::parse_typed_length(value) else {
                    return Some(CmdResult::ReportError(
                        crate::t!("A numeric shell offset distance is required.").into_owned(),
                    ));
                };
                if !distance.is_finite() || distance.abs() <= f64::EPSILON {
                    return Some(CmdResult::ReportError(
                        crate::t!("Value must be nonzero.").into_owned(),
                    ));
                }
                self.default_distance = distance;
                self.finish(distance)
            }
            ShellStep::SelectSolid => return None,
        };
        Some(result)
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            ShellStep::RemoveFaces | ShellStep::AddFaces => {
                self.step = ShellStep::Distance;
                CmdResult::NeedPoint
            }
            ShellStep::Distance => self.finish(self.default_distance),
            _ => CmdResult::Cancel,
        }
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        matches!(self.step, ShellStep::RemoveFaces | ShellStep::AddFaces)
            .then(|| self.undo_face_action())
    }

    fn input_kind(&self) -> InputKind {
        if matches!(self.step, ShellStep::SelectSolid) {
            InputKind::Point
        } else {
            InputKind::SingleToken
        }
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }
}

impl crate::command::PickInjection for ShellCommand {
    fn inject_before_entity_pick(&self) -> bool {
        matches!(self.step, ShellStep::SelectSolid)
    }
    fn inject_picked_entity(&mut self, entity: document::EntityType) {
        self.not_a_solid = !matches!(
            entity,
            document::EntityType::Solid3D(_) | document::EntityType::Body(_)
        );
    }
}

impl crate::command::EntityPickOptions for ShellCommand {
    fn entity_pick_accepts_last(&self) -> bool {
        self.step == ShellStep::SelectSolid
    }
    fn entity_pick_includes_fills(&self) -> bool {
        true
    }
    fn entity_pick_uses_surface_point(&self) -> bool {
        true
    }
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
    fn entity_pick_part(&self) -> Option<crate::scene::sub_select::PartPick> {
        matches!(self.step, ShellStep::RemoveFaces | ShellStep::AddFaces)
            .then_some(crate::scene::sub_select::PartPick::Face)
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["SHELL"]
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_shell_collects_face_edits_and_signed_distance() {
        let handle = Handle::new(42);
        let first = DVec3::new(1.0, 2.0, 3.0);
        let second = DVec3::new(4.0, 5.0, 6.0);
        let mut command = ShellCommand::direct(Some(handle));

        command.on_entity_pick(handle, first);
        command.on_text_input("ADD");
        command.on_entity_pick(handle, second);
        command.on_text_input("UNDO");
        command.on_text_input("ALL");
        assert!(matches!(command.on_enter(), CmdResult::NeedPoint));

        assert!(matches!(
            command.on_text_input("-0.5"),
            Some(CmdResult::Edit(DocumentEdit::SolidShell {
                handle: result_handle,
                actions,
                distance: -0.5,
            })) if result_handle == handle
                && actions == vec![ShellFaceAction::Remove(first), ShellFaceAction::AddAll]
        ));
    }

    #[test]
    fn invalid_distance_keeps_the_distance_step_active() {
        let mut command = ShellCommand::direct(Some(Handle::new(7)));
        command.on_enter();

        assert!(matches!(
            command.on_text_input("zero"),
            Some(CmdResult::ReportError(_))
        ));
        assert!(matches!(
            command.on_text_input("0.25"),
            Some(CmdResult::Edit(DocumentEdit::SolidShell { distance: 0.25, .. }))
        ));
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::modules::draw::draw::typed_units_tests::in_units;

    /// SHELL reads its offset distance as a length.
    #[test]
    fn shell_reads_its_distance_with_units() {
        in_units(4, || {
            let mut command = ShellCommand::direct(Some(Handle::new(7)));
            command.step = ShellStep::Distance;
            let _ = command.on_text_input("1cm");
            assert_eq!(command.default_distance, 10.0);
        });
    }
}

#[cfg(test)]
#[path = "shell_prompt_units_tests.rs"]
mod shell_prompt_units_tests;
