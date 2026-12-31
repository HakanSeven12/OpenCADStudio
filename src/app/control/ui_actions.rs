//! `ui_action`: one press, choice or typed value in the windows and panels,
//! by the name a client gives. Each area of the interface has its own module.

use super::*;

mod blocks;
mod dialogs;
mod drawing;
mod general;
mod import;
mod palettes;
mod ribbon;
mod sheet_sets;
mod styles;
mod survey;
mod tables;
mod text;

/// What an action comes to.
enum UiStep {
    /// The message its control sends.
    Send(Box<Message>),
    /// Its work is done; this is what is left to run.
    Done(Task<Message>),
}

/// The actions of one area: the step of the action, or `None` when the area
/// has no action of that name.
type UiArea = fn(&mut OpenCADStudio, &str, &Value) -> Result<Option<UiStep>, Value>;

const AREAS: [UiArea; 12] = [
    OpenCADStudio::ui_palettes_action,
    OpenCADStudio::ui_blocks_action,
    OpenCADStudio::ui_tables_action,
    OpenCADStudio::ui_sheet_sets_action,
    OpenCADStudio::ui_styles_action,
    OpenCADStudio::ui_text_action,
    OpenCADStudio::ui_survey_action,
    OpenCADStudio::ui_import_action,
    OpenCADStudio::ui_drawing_action,
    OpenCADStudio::ui_ribbon_action,
    OpenCADStudio::ui_dialogs_action,
    OpenCADStudio::ui_general_action,
];

impl OpenCADStudio {
    pub(super) fn control_ui_action(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let name = string(req, "name")?;
        // The scale windows set Ctrl/Shift for one click only.
        let modifiers = (self.keys.ctrl_down, self.keys.shift_down);
        // Without a prompt there is no failed open to retry.
        if name == "recovery_accept" && !self.focus_dialog(crate::app::ModalKind::RecoveryPrompt) {
            return Ok(Task::none());
        }
        // The buttons of "the open dialog" press the front-most one when no
        // dialog is swapped in.
        if matches!(
            name,
            "dialog_ok"
                | "dialog_answer"
                | "dialog_page"
                | "dialog_discard"
                | "dialog_cancel"
                | "pdf_dialog_ok"
                | "pdf_layer_toggle"
                | "table_cell_dialog"
        ) && self.active_modal.is_none()
        {
            if let Some(kind) = self.tool_ui.tool_windows.last().map(|tool| tool.kind) {
                self.enter_tool(kind);
            }
        }
        match name {
            "conversion_loss_save_anyway" | "conversion_loss_back" => {
                self.focus_dialog(crate::app::ModalKind::ConversionLoss);
            }
            #[cfg(not(target_arch = "wasm32"))]
            "external_change_reload"
            | "external_change_overwrite"
            | "external_change_save_as"
            | "external_change_cancel" => {
                self.focus_dialog(crate::app::ModalKind::ExternalChange);
            }
            _ => {}
        }
        let msg = match self.ui_action_step(name, req)? {
            UiStep::Send(msg) => *msg,
            UiStep::Done(task) => return Ok(task),
        };
        // A dialog's message goes through its window as its buttons' do:
        // after each message an open dialog parks as a tool window, and
        // only a message routed to it closes its window.
        let msg = match &msg {
            Message::TraverseSettings(_) => self.to_open_tool(crate::app::ModalKind::TraverseSettings, msg),
            Message::TraverseUnsaved(_) => self.to_open_tool(crate::app::ModalKind::TraverseUnsaved, msg),
            // A file chosen for the window arrives from its file dialog,
            // outside the window.
            Message::TraverseAdjust(a) if !matches!(a, crate::ui::window::traverse_adjust::AdjustMsg::ApplyPath(_) | crate::ui::window::traverse_adjust::AdjustMsg::ReportPath(..) | crate::ui::window::traverse_adjust::AdjustMsg::SourcePath(_)) => self.to_open_tool(crate::app::ModalKind::TraverseAdjust, msg),
            Message::TraverseAdjustSettings(_) => self.to_open_tool(crate::app::ModalKind::TraverseAdjustSettings, msg),
            _ => msg,
        };
        let task = self.update(msg);
        (self.keys.ctrl_down, self.keys.shift_down) = modifiers;
        Ok(task)
    }

    /// `m` sent through the window of dialog `kind` while it is open but
    /// parked (not the active modal), as a click in that window is.
    fn to_open_tool(&self, kind: crate::app::ModalKind, m: Message) -> Message {
        if self.active_modal != Some(kind) && self.tool_open(kind) {
            Message::ToolWindow(kind, Box::new(m))
        } else {
            m
        }
    }

    /// Runs the action `name` in the area it belongs to.
    fn ui_action_step(&mut self, name: &str, req: &Value) -> Result<UiStep, Value> {
        for area in AREAS {
            if let Some(step) = area(self, name, req)? {
                return Ok(step);
            }
        }
        Err(failure(
            "unknown_action",
            "Read commands.actions for supported action IDs",
        ))
    }
}
