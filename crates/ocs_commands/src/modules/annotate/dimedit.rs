// DIMEDIT — edit dimension text, rotation, extension-line obliquing or home position.

use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, DimensionEditOperation, InputKind};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::t;
use crate::command::result::DocumentEdit;

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../assets/icons/dim_edit.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "DIMEDIT",
        label: "Dim Edit",
        icon: ICON,
        event: ModuleEvent::Command("DIMEDIT".to_string()),
    }
}

enum Step {
    Choose,
    NewText,
    Rotate,
    /// Oblique asks its angle after the dimensions are picked.
    Oblique(Vec<Handle>),
    Select(DimensionEditOperation),
    SelectOblique,
}

pub struct DimEditCommand {
    step: Step,
}

impl Default for DimEditCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl DimEditCommand {
    pub fn new() -> Self {
        Self { step: Step::Choose }
    }

    fn select(&mut self, operation: DimensionEditOperation) -> CmdResult {
        self.step = Step::Select(operation);
        CmdResult::NeedPoint
    }
}

impl CadCommand for DimEditCommand {
    fn name(&self) -> &'static str {
        "DIMEDIT"
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Choose => {
                t!("DIMEDIT  Enter type of dimension editing [Home/New/Rotate/Oblique] <Home>:")
                    .into_owned()
            }
            Step::NewText => t!("DIMEDIT  Enter new dimension text <measured value>:").into_owned(),
            Step::Rotate => t!("DIMEDIT  Specify angle for dimension text:").into_owned(),
            Step::Oblique(_) => {
                t!("DIMEDIT  Enter obliquing angle (press ENTER for none):").into_owned()
            }
            Step::Select(_) | Step::SelectOblique => t!("DIMEDIT  Select objects:").into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if !matches!(self.step, Step::Choose) {
            return Vec::new();
        }
        vec![
            CmdOption::new("Home", "HOME"),
            CmdOption::new("New", "NEW"),
            CmdOption::new("Rotate", "ROTATE"),
            CmdOption::new("Oblique", "OBLIQUE"),
        ]
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::NewText => InputKind::FreeText,
            Step::Select(_) | Step::SelectOblique => InputKind::Point,
            Step::Choose | Step::Rotate | Step::Oblique(_) => InputKind::SingleToken,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let value = text.trim();
        let keyword = value.to_ascii_uppercase();
        if let Step::Oblique(handles) = &mut self.step {
            return crate::entities::common::parse_typed_angle(value)
                .map(f64::to_degrees)
                .filter(|degrees| (-85.0..=85.0).contains(degrees))
                .map(|degrees| CmdResult::Edit(DocumentEdit::EditDimensions {
                    handles: std::mem::take(handles),
                    operation: DimensionEditOperation::Oblique(degrees),
                }));
        }
        match self.step {
            Step::Choose => match keyword.as_str() {
                "H" | "HOME" => Some(self.select(DimensionEditOperation::Home)),
                "N" | "NEW" => {
                    self.step = Step::NewText;
                    Some(CmdResult::NeedPoint)
                }
                "R" | "ROTATE" => {
                    self.step = Step::Rotate;
                    Some(CmdResult::NeedPoint)
                }
                "O" | "OBLIQUE" => {
                    self.step = Step::SelectOblique;
                    Some(CmdResult::NeedPoint)
                }
                _ => None,
            },
            Step::NewText => Some(
                self.select(DimensionEditOperation::NewText(if value == "<>" {
                    String::new()
                } else {
                    text.to_string()
                })),
            ),
            // The text angle is a direction, as every typed text rotation.
            Step::Rotate => crate::entities::common::parse_typed_direction(value)
                .map(|rotation| self.select(DimensionEditOperation::Rotate(rotation.to_degrees()))),
            Step::Oblique(_) | Step::Select(_) | Step::SelectOblique => None,
        }
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Choose => self.select(DimensionEditOperation::Home),
            Step::NewText => self.select(DimensionEditOperation::NewText(String::new())),
            Step::Oblique(ref mut handles) => CmdResult::Edit(DocumentEdit::EditDimensions {
                handles: std::mem::take(handles),
                operation: DimensionEditOperation::Oblique(0.0),
            }),
            Step::Rotate | Step::Select(_) | Step::SelectOblique => CmdResult::Cancel,
        }
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for DimEditCommand {
    fn is_selection_gathering(&self) -> bool {
        matches!(self.step, Step::Select(_) | Step::SelectOblique)
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if matches!(self.step, Step::SelectOblique) {
            if handles.is_empty() {
                return CmdResult::Cancel;
            }
            self.step = Step::Oblique(handles);
            return CmdResult::NeedPoint;
        }
        let Step::Select(operation) = &self.step else {
            return CmdResult::Cancel;
        };
        if handles.is_empty() {
            CmdResult::Cancel
        } else {
            CmdResult::Edit(DocumentEdit::EditDimensions {
                handles,
                operation: operation.clone(),
            })
        }
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["DIMEDIT"]
});

inventory::submit!(crate::command::CommandStart {
    names: &["DIMEDIT"],
    start: || Box::new(DimEditCommand::new()),
});

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    /// DIMEDIT reads the obliquing angle as an angle and the text rotation as
    /// a direction, both handed on in degrees.
    #[test]
    fn dimedit_reads_its_angles() {
        let mut command = DimEditCommand::new();
        command.step = Step::Oblique(vec![Handle::new(1)]);
        assert!(matches!(
            command.on_text_input("50g"),
            Some(CmdResult::Edit(DocumentEdit::EditDimensions {
                operation: DimensionEditOperation::Oblique(d),
                ..
            })) if (d - 45.0).abs() < 1e-9
        ));
        let saved = crate::entities::common::unit_context();
        crate::entities::common::set_unit_context(crate::entities::common::UnitContext {
            angbase: std::f64::consts::FRAC_PI_2,
            ..saved
        });
        let mut command = DimEditCommand::new();
        command.step = Step::Rotate;
        let _ = command.on_text_input("0");
        crate::entities::common::set_unit_context(saved);
        assert!(matches!(
            command.step,
            Step::Select(DimensionEditOperation::Rotate(d)) if (d - 90.0).abs() < 1e-9
        ));
    }
}
