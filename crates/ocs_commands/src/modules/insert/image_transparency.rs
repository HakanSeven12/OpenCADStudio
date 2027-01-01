// TRANSPARENCY — whether raster images show their transparent pixels as
// transparent or draw every pixel in its stored colour.
//
//   Select image(s):
//   Enter transparency mode [ON/OFF/WHITE/SOURCE] <OFF>:
//   The default is the first image's current on/off state.

use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult};

pub struct TransparencyCommand {
    handles: Vec<Handle>,
    /// `None` while images are being selected; then the default mode.
    default_on: Option<bool>,
}

impl Default for TransparencyCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl TransparencyCommand {
    pub fn new() -> Self {
        Self {
            handles: Vec::new(),
            default_on: None,
        }
    }

    /// The mode prompt for images already chosen.
    pub fn mode(handles: Vec<Handle>, default_on: bool) -> Self {
        Self {
            handles,
            default_on: Some(default_on),
        }
    }

    fn apply(&mut self, mode: &str) -> CmdResult {
        CmdResult::Relaunch(
            format!("TRANSPARENCY {mode}"),
            std::mem::take(&mut self.handles),
        )
    }
}

impl CadCommand for TransparencyCommand {
    fn name(&self) -> &'static str {
        "TRANSPARENCY"
    }

    fn prompt(&self) -> String {
        match self.default_on {
            None => crate::t!("Select image(s):").into_owned(),
            Some(true) => {
                crate::t!("Enter transparency mode [ON/OFF/WHITE/SOURCE] <ON>:").into_owned()
            }
            Some(false) => {
                crate::t!("Enter transparency mode [ON/OFF/WHITE/SOURCE] <OFF>:").into_owned()
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.default_on {
            None => Vec::new(),
            Some(_) => ["ON", "OFF", "WHITE", "SOURCE"]
                .into_iter()
                .map(|mode| CmdOption::new(mode, mode))
                .collect(),
        }
    }

    fn wants_text_input(&self) -> bool {
        self.default_on.is_some()
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        self.default_on?;
        let mode = text.trim().to_ascii_uppercase();
        Some(match mode.as_str() {
            "" => self.on_enter(),
            "ON" | "OFF" | "WHITE" | "SOURCE" => self.apply(&mode),
            _ => CmdResult::ReportError("Invalid option keyword.".to_string()),
        })
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.default_on {
            None if self.handles.is_empty() => CmdResult::Cancel,
            // The app keeps only the images and asks for the mode.
            None => CmdResult::Relaunch(
                "TRANSPARENCY MODE".to_string(),
                std::mem::take(&mut self.handles),
            ),
            Some(on) => self.apply(if on { "ON" } else { "OFF" }),
        }
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for TransparencyCommand {
    fn is_selection_gathering(&self) -> bool {
        self.default_on.is_none()
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        self.handles = handles;
        CmdResult::NeedPoint
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mode_prompt_dispatches_both_mosaic_options() {
        for option in ["WHITE", "SOURCE"] {
            let handles = vec![Handle::new(42)];
            let mut command = TransparencyCommand::mode(handles.clone(), false);
            assert!(command.prompt().contains(option));
            let button = command
                .options()
                .into_iter()
                .find(|item| item.keyword == option)
                .unwrap();
            let chosen = command.on_text_input(&button.keyword.to_ascii_lowercase());
            assert!(matches!(chosen, Some(CmdResult::Relaunch(name, proposed))
                if name == format!("TRANSPARENCY {option}") && proposed == handles));
        }
    }
}
