//! LAYVPI: the layer of each clicked object stays visible in the current
//! viewport only; every other viewport of the layouts freezes it.

use super::layer_pick::ClickedLayer;
use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, EntityPickOptions, PickInjection};
use document::Handle;
use glam::DVec3;

pub struct LayVpiCommand {
    clicked: ClickedLayer,
    viewport: Handle,
    changes: usize,
}

impl LayVpiCommand {
    pub fn new(viewport: Handle) -> Self {
        Self { clicked: ClickedLayer::default(), viewport, changes: 0 }
    }
}

impl CadCommand for LayVpiCommand {
    fn name(&self) -> &'static str {
        "LAYVPI"
    }

    fn prompt(&self) -> String {
        crate::t!("LAYVPI  Select an object on the layer to be isolated in viewport or [Undo]:").into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        vec![CmdOption::new("Undo", "U")]
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, _point: DVec3) -> CmdResult {
        let Some(layer) = self.clicked.take(handle) else {
            return CmdResult::NeedPoint;
        };
        self.changes += 1;
        CmdResult::Edit(DocumentEdit::IsolateLayerInViewport { layer, viewport: self.viewport })
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().trim_start_matches('_').to_ascii_uppercase();
        matches!(word.as_str(), "U" | "UNDO").then(|| self.on_undo_step()).flatten()
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        if self.changes == 0 {
            return Some(CmdResult::ReportMessage(crate::t!("Nothing to undo.").into_owned()));
        }
        self.changes -= 1;
        Some(CmdResult::UndoDocument)
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Done
    }

    fn pick_injection(&self) -> Option<&dyn PickInjection> {
        Some(&self.clicked)
    }
    fn pick_injection_mut(&mut self) -> Option<&mut dyn PickInjection> {
        Some(&mut self.clicked)
    }
    fn entity_pick_options(&self) -> Option<&dyn EntityPickOptions> {
        Some(self)
    }
    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn EntityPickOptions> {
        Some(self)
    }
}

impl EntityPickOptions for LayVpiCommand {
    fn entity_pick_includes_fills(&self) -> bool {
        true
    }
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["LAYVPI"] });
