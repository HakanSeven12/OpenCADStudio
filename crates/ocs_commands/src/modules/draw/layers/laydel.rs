//! LAYDEL: the layers to delete, clicked or named, and the confirmation.

use super::layer_pick::{is_name_option, ClickedLayer, LayerNames};
use crate::command::result::DocumentEdit;
use crate::command::{
    CadCommand, CmdOption, CmdResult, CommandLineAssist, EntityPickOptions, InputKind, PickInjection,
};
use document::Handle;
use glam::DVec3;

pub struct LayDelCommand {
    clicked: ClickedLayer,
    names: LayerNames,
    current: String,
    chosen: Vec<String>,
    confirming: bool,
}

/// Why `layer` cannot be deleted, if so.
pub fn refusal(layer: &str, current: &str) -> Option<String> {
    if layer == "0" {
        return Some(crate::t!("LAYDEL: layer \"0\" cannot be deleted.").into_owned());
    }
    if layer.eq_ignore_ascii_case(current) {
        return Some(
            crate::t!("LAYDEL: cannot delete the current layer. Make another layer current first.")
                .into_owned(),
        );
    }
    layer.contains('|').then(|| {
        crate::tf!("LAYDEL: layer \"{layer}\" belongs to an external reference and cannot be deleted.")
            .into_owned()
    })
}

impl LayDelCommand {
    pub fn new(names: Vec<String>, current: &str) -> Self {
        Self {
            clicked: ClickedLayer::default(),
            names: LayerNames::new(names),
            current: current.to_string(),
            chosen: Vec::new(),
            confirming: false,
        }
    }

    fn selected(&self) -> String {
        let layers = self.chosen.join(", ");
        crate::tf!("Selected layers: {layers}.").into_owned()
    }

    fn choose(&mut self, layer: String) -> CmdResult {
        if let Some(message) = refusal(&layer, &self.current) {
            return CmdResult::ReportError(message);
        }
        if !self.chosen.contains(&layer) {
            self.chosen.push(layer);
        }
        CmdResult::ReportMeasurement(self.selected())
    }
}

impl CadCommand for LayDelCommand {
    fn name(&self) -> &'static str {
        "LAYDEL"
    }

    fn prompt(&self) -> String {
        if self.confirming {
            crate::t!("Do you wish to continue? [Yes/No] <No>:").into_owned()
        } else if self.names.asking {
            crate::t!("Enter layer name:").into_owned()
        } else if self.chosen.is_empty() {
            crate::t!("LAYDEL  Select object on layer to delete or [Name]:").into_owned()
        } else {
            crate::t!("LAYDEL  Select object on layer to delete or [Name/Undo]:").into_owned()
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.confirming {
            return vec![CmdOption::new("Yes", "Yes"), CmdOption::new("No", "No")];
        }
        if self.names.asking {
            return self.names.options();
        }
        let mut options = vec![CmdOption::new("Name", "N")];
        if !self.chosen.is_empty() {
            options.push(CmdOption::new("Undo", "U"));
        }
        options
    }

    fn needs_entity_pick(&self) -> bool {
        !self.confirming && !self.names.asking
    }

    fn on_entity_pick(&mut self, handle: Handle, _point: DVec3) -> CmdResult {
        match self.clicked.take(handle) {
            Some(layer) => self.choose(layer),
            None => CmdResult::NeedPoint,
        }
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn input_kind(&self) -> InputKind {
        if self.names.asking { InputKind::FreeText } else { InputKind::SingleToken }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().trim_start_matches('_').to_ascii_uppercase();
        if word.is_empty() {
            return Some(self.on_enter());
        }
        if self.confirming {
            return Some(match word.as_str() {
                "Y" | "YES" => CmdResult::Edit(DocumentEdit::DeleteLayers(std::mem::take(&mut self.chosen))),
                "N" | "NO" => CmdResult::Cancel,
                _ => CmdResult::NeedPoint,
            });
        }
        if self.names.asking {
            return Some(match self.names.choose(text) {
                Ok(layer) => self.choose(layer),
                Err(message) => CmdResult::ReportError(message),
            });
        }
        if is_name_option(text) {
            self.names.ask();
            return Some(CmdResult::NeedPoint);
        }
        matches!(word.as_str(), "U" | "UNDO").then(|| self.on_undo_step()).flatten()
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        if self.confirming || self.names.asking {
            return None;
        }
        Some(match self.chosen.pop() {
            None => CmdResult::ReportMessage(crate::t!("Nothing to undo.").into_owned()),
            Some(_) if self.chosen.is_empty() => CmdResult::NeedPoint,
            Some(_) => CmdResult::ReportMeasurement(self.selected()),
        })
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.names.asking {
            self.names.asking = false;
            return CmdResult::NeedPoint;
        }
        if self.confirming || self.chosen.is_empty() {
            return CmdResult::Cancel;
        }
        self.confirming = true;
        let layers = self.chosen.join(", ");
        CmdResult::ReportMeasurement(format!(
            "{}\n{}",
            crate::t!("******** WARNING ********"),
            crate::tf!("You are about to delete these layers and every object on them: {layers}.")
        ))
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
    fn command_line_assist(&self) -> Option<&dyn CommandLineAssist> {
        Some(self)
    }
    fn command_line_assist_mut(&mut self) -> Option<&mut dyn CommandLineAssist> {
        Some(self)
    }
}

impl CommandLineAssist for LayDelCommand {
    fn on_live_input(&mut self, input: &str) -> bool {
        self.names.narrow(input)
    }
}

impl EntityPickOptions for LayDelCommand {
    fn entity_pick_includes_fills(&self) -> bool {
        true
    }
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["LAYDEL"] });
