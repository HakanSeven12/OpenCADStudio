// POINTCLOUDSTYLIZE — colour the chosen point clouds by one stylization.
//
//   Select point cloud objects:
//   Enter a stylization option [RGB/Object color/Intensity/Elevation/Normal/Classification] <RGB>:
//   1 point cloud(s) stylized
//
// The option offered is the last one chosen. The host applies it (one undo
// step) and reports clouds that lack the data.

use std::sync::Mutex;

use document::types::Handle;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};

/// The options with their stored stylization values.
pub const OPTIONS: [(&str, &str, i16); 6] = [
    ("RGB", "R", 1),
    ("Object color", "O", 2),
    ("Intensity", "I", 5),
    ("Elevation", "E", 4),
    ("Normal", "N", 3),
    ("Classification", "C", 6),
];

ocs_base::per_thread! {
    /// The option last chosen (RGB to begin with).
    static LAST: Mutex<usize> = Mutex::new(0);
}

pub struct PointCloudStylizeCommand {
    handles: Vec<Handle>,
}

impl PointCloudStylizeCommand {
    pub fn new(handles: Vec<Handle>) -> Self {
        Self { handles }
    }
}

impl CadCommand for PointCloudStylizeCommand {
    fn name(&self) -> &'static str {
        "POINTCLOUDSTYLIZE"
    }

    fn prompt(&self) -> String {
        let last = LAST.with(|value| *value).lock().map(|v| *v).unwrap_or(0);
        crate::tf!(
            "Enter a stylization option [RGB/Object color/Intensity/Elevation/Normal/Classification] <{}>:",
            OPTIONS[last].0
        ).into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        OPTIONS
            .iter()
            .map(|(name, key, _)| CmdOption::new(name, key))
            .collect()
    }

    fn input_kind(&self) -> InputKind {
        InputKind::SingleToken
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim().to_ascii_uppercase();
        let chosen = if text.is_empty() {
            LAST.with(|value| *value).lock().map(|v| *v).unwrap_or(0)
        } else {
            match OPTIONS.iter().position(|(name, key, _)| {
                text == *key
                    || (text.len() >= key.len() && name.to_ascii_uppercase().starts_with(&text))
            }) {
                Some(at) => at,
                None => {
                    return Some(CmdResult::ReportError(
                        "Invalid option keyword.".to_string(),
                    ))
                }
            }
        };
        if let Ok(mut last) = LAST.with(|value| *value).lock() {
            *last = chosen;
        }
        let handles: Vec<String> = self
            .handles
            .iter()
            .map(|h| format!("{:X}", h.value()))
            .collect();
        Some(CmdResult::Dispatch(format!(
            "_PCSTYLIZEAPPLY {} {}",
            OPTIONS[chosen].2,
            handles.join(" ")
        )))
    }

    fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        self.on_text_input("").unwrap_or(CmdResult::Cancel)
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["POINTCLOUDSTYLIZE"]
});

// POINTCLOUDCOLORMAP — the Point Cloud Color Map dialog.
//
//   Select point cloud or [None] <None>:
//
// A picked cloud opens the dialog for it; None (or Enter) for the
// drawing's default schemes.
pub struct PointCloudColorMapCommand {
    picked: Option<document::EntityType>,
}

impl Default for PointCloudColorMapCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl PointCloudColorMapCommand {
    pub fn new() -> Self {
        Self { picked: None }
    }
}

impl CadCommand for PointCloudColorMapCommand {
    fn name(&self) -> &'static str {
        "POINTCLOUDCOLORMAP"
    }

    fn prompt(&self) -> String {
        "Select point cloud or [None] <None>:".to_string()
    }

    fn options(&self) -> Vec<CmdOption> {
        vec![CmdOption::new("None", "N")]
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn point_step_accepts_keywords(&self) -> bool {
        true
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: glam::DVec3) -> CmdResult {
        match self.picked.take() {
            Some(entity) if crate::scene::is_point_cloud(&entity) => {
                CmdResult::Dispatch(format!("_PCCOLORMAP {:X}", handle.value()))
            }
            // Anything else: the prompt again.
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        match text.trim().to_ascii_uppercase().as_str() {
            "" | "N" | "NONE" => Some(CmdResult::Dispatch("_PCCOLORMAP".to_string())),
            _ => Some(CmdResult::ReportError(
                "Invalid option keyword.".to_string(),
            )),
        }
    }

    fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Dispatch("_PCCOLORMAP".to_string())
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for PointCloudColorMapCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: document::EntityType) {
        self.picked = Some(entity);
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["POINTCLOUDCOLORMAP"]
});
