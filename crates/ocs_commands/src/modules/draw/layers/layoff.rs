use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, EntityPickOptions, PickInjection};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use document::Handle;
use glam::DVec3;

pub fn tool() -> ToolDef {
    ToolDef {
        id: "LAYOFF",
        label: "Layer Off",
        icon: IconKind::Svg(include_bytes!(
            "../../../../../../assets/icons/layers/layoff.svg"
        )),
        event: ModuleEvent::Command("LAYOFF".to_string()),
    }
}

/// LAYOFF's one-at-a-time mode. Each pick is a document edit and the
/// command remains active until Enter or Escape.
#[derive(Default)]
pub struct LayoffInstantCommand {
    picked: Option<(Handle, String)>,
    /// The picked object is a block reference, whose parts can show on
    /// layers of their own.
    picked_reference: bool,
    changes: usize,
}

impl CadCommand for LayoffInstantCommand {
    fn name(&self) -> &'static str {
        "LAYOFF"
    }

    fn prompt(&self) -> String {
        crate::t!("LAYOFF  Select an object on the layer to be turned off or [Undo/Mode]:")
            .into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        vec![CmdOption::new("Undo", "U"), CmdOption::new("Mode", "MODE")]
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, _point: DVec3) -> CmdResult {
        let Some((picked_handle, layer)) = self.picked.take() else {
            if handle.is_null() {
                return CmdResult::NeedPoint;
            }
            return CmdResult::ReportMessage(
                crate::t!("The layer of that object is already off.").into_owned(),
            );
        };
        if picked_handle != handle || handle.is_null() {
            return CmdResult::NeedPoint;
        }
        self.changes += 1;
        CmdResult::Edit(DocumentEdit::SetLayerOn { layer, on: false })
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        match text
            .trim()
            .trim_start_matches('_')
            .to_ascii_uppercase()
            .as_str()
        {
            "U" | "UNDO" => self.on_undo_step(),
            "M" | "MODE" => Some(CmdResult::Dispatch("LAYOFF MODE".to_string())),
            _ => None,
        }
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        if self.changes == 0 {
            return Some(CmdResult::ReportMessage(
                crate::t!("Nothing to undo.").into_owned(),
            ));
        }
        self.changes -= 1;
        Some(CmdResult::UndoDocument)
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Done
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn pick_injection(&self) -> Option<&dyn PickInjection> {
        Some(self)
    }
    fn pick_injection_mut(&mut self) -> Option<&mut dyn PickInjection> {
        Some(self)
    }
    fn entity_pick_options(&self) -> Option<&dyn EntityPickOptions> {
        Some(self)
    }
    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn EntityPickOptions> {
        Some(self)
    }
}

impl PickInjection for LayoffInstantCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }

    fn inject_picked_entity(&mut self, entity: document::EntityType) {
        self.picked_reference = matches!(entity, document::EntityType::Insert(_));
        let common = entity.common();
        self.picked = Some((common.handle, common.layer.clone()));
    }

    fn inject_picked_layer(&mut self, drawn_on: &str) {
        // The layer that shows the clicked part: turning the reference's own
        // layer off leaves the members on other layers visible.
        if let Some((_, layer)) = self.picked.as_mut().filter(|_| self.picked_reference) {
            *layer = drawn_on.to_string();
        }
    }

    fn inject_picked_from(&mut self, document: &document::Document) {
        if let Some((handle, name)) = self.picked.take() {
            self.picked = document
                .layers
                .get(&name)
                .filter(|layer| !layer.flags.off)
                .map(|layer| (handle, layer.name.clone()));
        }
    }
}

impl EntityPickOptions for LayoffInstantCommand {
    fn entity_pick_includes_fills(&self) -> bool {
        true
    }

    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
}
