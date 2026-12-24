// DIMTEDIT — reposition, justify, home or rotate existing dimension text.

use document::entities::{AttachmentPointType, Dimension};
use document::{EntityType, Handle};
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;
use crate::t;
use crate::command::result::DocumentEdit;

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../assets/icons/dim_tedit.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "DIMTEDIT",
        label: "Dim Text Edit",
        icon: ICON,
        event: ModuleEvent::Command("DIMTEDIT".to_string()),
    }
}

enum Step {
    PickDim,
    PickTextPos {
        handle: Handle,
        entity: Option<EntityType>,
    },
    EnterAngle {
        handle: Handle,
        entity: Option<EntityType>,
    },
}

pub struct DimTeditCommand {
    step: Step,
    picked_entity: Option<EntityType>,
    /// The option a ribbon button chose before the pick (L, R, C or A).
    preset: Option<&'static str>,
}

impl Default for DimTeditCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl DimTeditCommand {
    pub fn new() -> Self {
        Self {
            step: Step::PickDim,
            picked_entity: None,
            preset: None,
        }
    }

    /// DIMTEDIT that takes `option` (L, R, C or A) once the dimension is
    /// picked, as the Dimensions panel's text buttons run it.
    pub fn with_option(option: &'static str) -> Self {
        Self {
            preset: Some(option),
            ..Self::new()
        }
    }

    /// The text goes back to where the style puts it.
    fn finish_home(handle: Handle, entity: &mut Option<EntityType>) -> CmdResult {
        let Some(mut entity) = entity.take() else {
            return CmdResult::NeedPoint;
        };
        let EntityType::Dimension(dimension) = &mut entity else {
            return CmdResult::Cancel;
        };
        let base = dimension.base_mut();
        base.text_middle_point = document::types::Vector3::ZERO;
        base.insertion_point = document::types::Vector3::ZERO;
        base.text_user_positioned = false;
        base.attachment_point = AttachmentPointType::MiddleCenter;
        CmdResult::Edit(DocumentEdit::UpdateEntityAndFinish { handle, entity })
    }
}

impl CadCommand for DimTeditCommand {
    fn name(&self) -> &'static str {
        "DIMTEDIT"
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::PickDim => t!("DIMTEDIT  Select dimension:").into_owned(),
            Step::PickTextPos { .. } => t!(
                "DIMTEDIT  Specify new location for dimension text or [Left/Right/Center/Home/Angle]:"
            )
            .into_owned(),
            Step::EnterAngle { .. } => {
                t!("DIMTEDIT  Specify angle for dimension text:").into_owned()
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if !matches!(self.step, Step::PickTextPos { .. }) {
            return Vec::new();
        }
        vec![
            CmdOption::new("Left", "LEFT"),
            CmdOption::new("Right", "RIGHT"),
            CmdOption::new("Center", "CENTER"),
            CmdOption::new("Home", "HOME"),
            CmdOption::new("Angle", "ANGLE"),
        ]
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::EnterAngle { .. } => InputKind::SingleToken,
            Step::PickDim | Step::PickTextPos { .. } => InputKind::Point,
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, Step::PickTextPos { .. })
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::PickDim)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn on_entity_pick(&mut self, handle: Handle, _point: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        if !matches!(self.picked_entity.as_ref(), Some(EntityType::Dimension(_))) {
            self.picked_entity = None;
            return CmdResult::ReportError(t!("DIMTEDIT: select a dimension.").into_owned());
        }
        self.step = Step::PickTextPos {
            handle,
            entity: self.picked_entity.take(),
        };
        if let Some(option) = self.preset.take() {
            return self.on_text_input(option).unwrap_or(CmdResult::NeedPoint);
        }
        CmdResult::NeedPoint
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let keyword = text.trim().to_ascii_uppercase();
        match &mut self.step {
            Step::PickTextPos { handle, entity } => match keyword.as_str() {
                // The host places these: how far the text stands from the
                // extension line depends on the style and the font.
                "L" | "LEFT" => Some(CmdResult::Dispatch(format!("_DIMTEXTBESIDE {:X} LEFT", handle.value()))),
                "R" | "RIGHT" => Some(CmdResult::Dispatch(format!("_DIMTEXTBESIDE {:X} RIGHT", handle.value()))),
                "C" | "CENTER" => Some(CmdResult::Dispatch(format!("_DIMTEXTBESIDE {:X} CENTER", handle.value()))),
                "H" | "HOME" => Some(Self::finish_home(*handle, entity)),
                "A" | "ANGLE" => {
                    let handle = *handle;
                    let entity = entity.take();
                    self.step = Step::EnterAngle { handle, entity };
                    Some(CmdResult::NeedPoint)
                }
                _ => None,
            },
            Step::EnterAngle { handle, entity } => {
                // The text angle is a direction, as every typed text rotation.
                let rotation = crate::entities::common::parse_typed_direction(text)?;
                let Some(mut entity) = entity.take() else {
                    return Some(CmdResult::NeedPoint);
                };
                let EntityType::Dimension(dimension) = &mut entity else {
                    return Some(CmdResult::Cancel);
                };
                dimension.base_mut().text_rotation = rotation;
                Some(CmdResult::Edit(DocumentEdit::UpdateEntityAndFinish {
                    handle: *handle,
                    entity,
                }))
            }
            Step::PickDim => None,
        }
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        let Step::PickTextPos { handle, entity } = &mut self.step else {
            return CmdResult::NeedPoint;
        };
        let Some(mut entity) = entity.take() else {
            return CmdResult::NeedPoint;
        };
        let EntityType::Dimension(dimension) = &mut entity else {
            return CmdResult::Cancel;
        };
        let point = document::types::Vector3::new(point.x, point.y, point.z);
        let base = dimension.base_mut();
        base.text_middle_point = point;
        base.insertion_point = point;
        base.text_user_positioned = true;
        CmdResult::Edit(DocumentEdit::UpdateEntityAndFinish {
            handle: *handle,
            entity,
        })
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_mouse_move(&mut self, point: DVec3) -> Option<WireModel> {
        if !matches!(self.step, Step::PickTextPos { .. }) {
            return None;
        }
        let d = 0.2_f64;
        Some(WireModel::solid_f64(
            "dimtedit_preview".into(),
            vec![
                [point.x - d, point.y - d, point.z],
                [point.x + d, point.y - d, point.z],
                [point.x + d, point.y + d, point.z],
                [point.x - d, point.y + d, point.z],
                [point.x - d, point.y - d, point.z],
            ],
            WireModel::CYAN,
            false,
        ))
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::EntityPickOptions for DimTeditCommand {
    fn entity_pick_accepts_last(&self) -> bool {
        matches!(self.step, Step::PickDim)
    }
}

impl crate::command::PickInjection for DimTeditCommand {
    fn inject_before_entity_pick(&self) -> bool {
        matches!(self.step, Step::PickDim)
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        match &mut self.step {
            Step::PickTextPos { entity: slot, .. } | Step::EnterAngle { entity: slot, .. } => {
                *slot = Some(entity);
            }
            Step::PickDim => self.picked_entity = Some(entity),
        }
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["DIMTED", "DIMTEDIT"]
});

inventory::submit!(crate::command::CommandStart::new(
    &["DIMTEDIT", "DIMTED"],
    || Box::new(DimTeditCommand::new())
));

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use document::entities::{Dimension, DimensionLinear};
    use document::types::Vector3;

    /// DIMTEDIT reads the text angle as a direction: it counts from ANGBASE.
    #[test]
    fn dimtedit_reads_the_text_angle_as_a_direction() {
        let dimension =
            DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        let mut command = DimTeditCommand::new();
        command.step = Step::EnterAngle {
            handle: Handle::new(1),
            entity: Some(EntityType::Dimension(Box::new(Dimension::Linear(
                dimension,
            )))),
        };
        let saved = crate::entities::common::unit_context();
        crate::entities::common::set_unit_context(crate::entities::common::UnitContext {
            angbase: std::f64::consts::FRAC_PI_2,
            ..saved
        });
        let result = command.on_text_input("0");
        crate::entities::common::set_unit_context(saved);
        let Some(CmdResult::Edit(DocumentEdit::UpdateEntityAndFinish { entity, .. })) = result
        else {
            panic!("expected the dimension");
        };
        let EntityType::Dimension(dimension) = entity else {
            panic!("not a dimension");
        };
        let rotation = dimension.base().text_rotation;
        assert!(
            (rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-12,
            "{rotation}"
        );
    }
}
