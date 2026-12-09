// DIMSPACE command — adjust the spacing between parallel linear/aligned dimensions.
//
// Workflow:
//   1. Select the base dimension
//   2. Select the other dimensions to space (click each, Enter to finish)
//   3. Enter a non-negative spacing value, or choose Auto

use document::{EntityType, Handle};
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, SelectionEntity};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::t;
use crate::command::result::DocumentEdit;

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../assets/icons/dim_space.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "DIMSPACE",
        label: "Dim Space",
        icon: ICON,
        event: ModuleEvent::Command("DIMSPACE".to_string()),
    }
}

enum Step {
    PickBase,
    PickOthers { base: Handle, others: Vec<Handle> },
    EnterSpacing { base: Handle, others: Vec<Handle> },
}

pub struct DimSpaceCommand {
    step: Step,
    picked_entity: Option<EntityType>,
    /// DIM's aliGn: the dimensions are lined up with the base (no spacing
    /// is asked).
    align: bool,
}

impl Default for DimSpaceCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl DimSpaceCommand {
    pub fn new() -> Self {
        Self {
            step: Step::PickBase,
            picked_entity: None,
            align: false,
        }
    }

    /// DIM's aliGn option.
    pub fn aligning() -> Self {
        Self {
            align: true,
            ..Self::new()
        }
    }
}

impl CadCommand for DimSpaceCommand {
    fn name(&self) -> &'static str {
        if self.align {
            "DIM"
        } else {
            "DIMSPACE"
        }
    }

    fn prompt(&self) -> String {
        if self.align {
            return match &self.step {
                Step::PickBase => crate::tr!("dim-cmd", "align-base"),
                _ => crate::tr!("dim-cmd", "align-others"),
            };
        }
        match &self.step {
            Step::PickBase => t!("DIMSPACE  Select base dimension:").into_owned(),
            Step::PickOthers { .. } => t!("DIMSPACE  Select dimensions to space:").into_owned(),
            Step::EnterSpacing { .. } => {
                t!("DIMSPACE  Specify distance between dimensions or [Auto] <Auto>:").into_owned()
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        matches!(self.step, Step::EnterSpacing { .. })
            .then(|| vec![CmdOption::new("Auto", "AUTO")])
            .unwrap_or_default()
    }

    fn input_kind(&self) -> InputKind {
        if matches!(self.step, Step::EnterSpacing { .. }) {
            InputKind::SingleToken
        } else {
            InputKind::Point
        }
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::PickBase)
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        match &mut self.step {
            Step::PickBase => {
                if !matches!(
                    self.picked_entity
                        .take()
                        .as_ref()
                        .and_then(crate::entities::dimension::as_dimension),
                    Some(
                        document::entities::Dimension::Linear(_)
                            | document::entities::Dimension::Aligned(_)
                    )
                ) {
                    return CmdResult::ReportError(
                        t!("DIMSPACE: select a linear or aligned dimension.").into_owned(),
                    );
                }
                self.step = Step::PickOthers {
                    base: handle,
                    others: vec![],
                };
                CmdResult::NeedPoint
            }
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if let Step::EnterSpacing { base, others } = &self.step {
            let token = text.trim();
            let spacing = if matches!(token.to_ascii_uppercase().as_str(), "A" | "AUTO") {
                None
            } else {
                let Some(value) = crate::entities::common::parse_typed_length(token) else {
                    return Some(CmdResult::ReportError(
                        t!("DIMSPACE: enter a non-negative spacing value or Auto.").into_owned(),
                    ));
                };
                if value < 0.0 {
                    return Some(CmdResult::ReportError(
                        t!("DIMSPACE: spacing value cannot be negative.").into_owned(),
                    ));
                }
                Some(value)
            };
            return Some(CmdResult::Edit(DocumentEdit::SpaceDimensions {
                base: *base,
                others: others.clone(),
                spacing,
            }));
        }
        None
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        if let (true, Step::PickOthers { base, others }) = (self.align, &self.step) {
            return CmdResult::Edit(DocumentEdit::SpaceDimensions {
                base: *base,
                others: others.clone(),
                spacing: Some(0.0),
            });
        }
        if matches!(self.step, Step::EnterSpacing { .. }) {
            return self.on_text_input("AUTO").unwrap_or(CmdResult::Cancel);
        }
        CmdResult::Cancel
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_entities(&self) -> Option<&dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_entities_mut(&mut self) -> Option<&mut dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for DimSpaceCommand {
    fn is_selection_gathering(&self) -> bool {
        matches!(self.step, Step::PickOthers { .. })
    }
    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CmdResult {
        let Step::PickOthers { base, others } = &self.step else {
            return CmdResult::Cancel;
        };
        // DIM's aliGn keeps gathering until Enter, like its other selections.
        if self.align {
            return CmdResult::NeedPoint;
        }
        if others.is_empty() {
            return CmdResult::ReportError(
                t!("DIMSPACE: select one or more linear or aligned dimensions.").into_owned(),
            );
        }
        let base = *base;
        let others = others.clone();
        if self.align {
            return CmdResult::Edit(DocumentEdit::SpaceDimensions {
                base,
                others,
                spacing: Some(0.0),
            });
        }
        self.step = Step::EnterSpacing { base, others };
        CmdResult::NeedPoint
    }
}

impl crate::command::PickInjection for DimSpaceCommand {
    fn inject_before_entity_pick(&self) -> bool {
        matches!(self.step, Step::PickBase)
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked_entity = Some(entity);
    }
}

impl crate::command::SelectionEntities for DimSpaceCommand {
    fn needs_selection_entities(&self) -> bool {
        true
    }
    fn inject_selection_entities(&mut self, entities: Vec<SelectionEntity>) {
        let Step::PickOthers { base, others } = &mut self.step else {
            return;
        };
        others.clear();
        for selected in entities {
            if selected.handle != *base
                && matches!(
                    crate::entities::dimension::as_dimension(&selected.entity),
                    Some(
                        document::entities::Dimension::Linear(_)
                            | document::entities::Dimension::Aligned(_)
                    )
                )
                && !others.contains(&selected.handle)
            {
                others.push(selected.handle);
            }
        }
    }
}

impl crate::command::SelectionOptions for DimSpaceCommand {
    fn selection_entities_exclude_locked(&self) -> bool {
        true
    }
}
inventory::submit!(crate::command::CommandRegistration {
    names: &["DIMSPACE", "DSPACE"]
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_spacing_returns_a_typed_edit() {
        let mut command = DimSpaceCommand {
            step: Step::EnterSpacing {
                base: Handle::from(2),
                others: vec![Handle::from(3)],
            },
            picked_entity: None,
            align: false,
        };
        let Some(CmdResult::Edit(DocumentEdit::SpaceDimensions {
            base,
            others,
            spacing,
        })) = command.on_text_input("Auto")
        else {
            panic!("expected dimension spacing edit");
        };
        assert_eq!(base, Handle::from(2));
        assert_eq!(others, vec![Handle::from(3)]);
        assert_eq!(spacing, None);
    }
}

inventory::submit!(crate::command::CommandStart {
    names: &["DIMSPACE", "DSPACE"],
    start: || Box::new(DimSpaceCommand::new()),
});

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::modules::draw::draw::typed_units_tests::in_units;

    /// DIMSPACE reads its spacing as a length.
    #[test]
    fn dimspace_reads_its_spacing_with_units() {
        in_units(4, || {
            let mut command = DimSpaceCommand::new();
            command.step = Step::EnterSpacing {
                base: Handle::new(1),
                others: vec![Handle::new(2)],
            };
            assert!(matches!(
                command.on_text_input("1cm"),
                Some(CmdResult::Edit(DocumentEdit::SpaceDimensions {
                    spacing: Some(s),
                    ..
                })) if s == 10.0
            ));
        });
    }
}
