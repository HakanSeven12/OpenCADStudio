// Match Layer tool — ribbon definition + CadCommand implementation.


// ── CadCommand implementation ─────────────────────────────────────────────

use document::Handle;
use glam::DVec3;

use super::layer_pick::{is_name_option, LayerNames};
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::scene::model::wire_model::WireModel;
use crate::command::result::{DocumentEdit, LayerSource};

pub struct LayMatchCommand {
    dest_handles: Vec<Handle>,
    gathering: bool,
    /// COPYTOLAYER: create copies, then offer COPY's placement step.
    copy: bool,
    names: LayerNames,
}

impl LayMatchCommand {
    pub fn new(dest: Vec<Handle>) -> Self {
        Self {
            gathering: dest.is_empty(),
            dest_handles: dest,
            copy: false,
            names: LayerNames::new(Vec::new()),
        }
    }

    pub fn copy_to_layer(dest: Vec<Handle>) -> Self {
        Self {
            gathering: dest.is_empty(),
            dest_handles: dest,
            copy: true,
            names: LayerNames::new(Vec::new()),
        }
    }
}

impl LayMatchCommand {
    /// The layers the Name option of the target step lists.
    pub fn with_layers(mut self, names: Vec<String>) -> Self {
        self.names = LayerNames::new(names);
        self
    }
}

impl CadCommand for LayMatchCommand {
    fn name(&self) -> &'static str {
        if self.copy {
            "COPYTOLAYER"
        } else {
            "LAYMATCH"
        }
    }

    fn prompt(&self) -> String {
        if self.names.asking {
            return crate::t!("Enter layer name:").into_owned();
        }
        if self.copy {
            return if self.gathering {
                crate::t!("COPYTOLAYER  Select objects to copy:").into_owned()
            } else {
                crate::t!("COPYTOLAYER  Select an object on the destination layer or [Name]:").into_owned()
            };
        }
        if self.gathering {
            crate::t!("LAYMATCH  Select objects to change layer:").into_owned()
        } else {
            crate::t!("LAYMATCH  Select source object to match layer from or [Name]:").into_owned()
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.names.asking {
            self.names.options()
        } else if self.gathering {
            Vec::new()
        } else {
            vec![CmdOption::new("Name", "N")]
        }
    }

    fn input_kind(&self) -> InputKind {
        if self.names.asking {
            InputKind::FreeText
        } else if self.gathering {
            InputKind::Point
        } else {
            InputKind::SingleToken
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.names.asking {
            if text.trim().is_empty() {
                return Some(self.on_enter());
            }
            return Some(match self.names.choose(text) {
                Ok(layer) => CmdResult::Edit(DocumentEdit::MatchEntityLayer {
                    dest: std::mem::take(&mut self.dest_handles),
                    to: LayerSource::Name(layer),
                    copy: self.copy,
                }),
                Err(message) => CmdResult::ReportError(message),
            });
        }
        if self.gathering || !is_name_option(text) {
            return None;
        }
        self.names.ask();
        Some(CmdResult::NeedPoint)
    }

    fn command_line_assist(&self) -> Option<&dyn crate::command::CommandLineAssist> {
        Some(self)
    }

    fn command_line_assist_mut(&mut self) -> Option<&mut dyn crate::command::CommandLineAssist> {
        Some(self)
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> CmdResult {
        if self.names.asking {
            self.names.asking = false;
            return CmdResult::NeedPoint;
        }
        if self.gathering && !self.dest_handles.is_empty() {
            self.gathering = false;
            // The next accumulated GUI selection must contain only the layer pick.
            return CmdResult::DeselectAndContinue;
        }
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn hover_entity(&self) -> Option<&dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn hover_entity_mut(&mut self) -> Option<&mut dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::CommandLineAssist for LayMatchCommand {
    fn on_live_input(&mut self, input: &str) -> bool {
        self.names.narrow(input)
    }
}

impl crate::command::SelectionGathering for LayMatchCommand {
    fn is_selection_gathering(&self) -> bool {
        !self.names.asking
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if self.gathering {
            // Each pick / box reports the whole selection, including removals.
            self.dest_handles = handles;
            return CmdResult::NeedPoint;
        }
        if handles.is_empty() {
            CmdResult::NeedPoint
        } else {
            // Phase 2 complete — first handle is the source object.
            let to = LayerSource::Object(handles[0]);
            CmdResult::Edit(DocumentEdit::MatchEntityLayer {
                dest: std::mem::take(&mut self.dest_handles),
                to,
                copy: self.copy,
            })
        }
    }
}

impl crate::command::HoverEntity for LayMatchCommand {
    fn on_hover_entity(&mut self, _handle: Handle, _pt: DVec3) -> Vec<WireModel> {
        vec![]
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["LAYMATCH", "LAYMCH", "LAYCUR", "COPYTOLAYER"]
}); // LayMatchCommand
