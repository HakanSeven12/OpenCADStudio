//! The command line, the undo list, the view and the display switches.

use super::*;
use crate::ui::messages::{ContextMenuMsg, LayoutMsg, PanelsMsg, StatusBarMsg, ViewCubeMsg};

impl OpenCADStudio {
    /// The step of the action `name`, or `None` when it is not one of these.
    pub(super) fn ui_general_action(&mut self, name: &str, req: &Value) -> Result<Option<UiStep>, Value> {
        let msg = match name {
            // Type `value` into the command line and press Enter.
            "command_submit" => {
                self.command_line.input = req["value"].as_str().unwrap_or("").to_string();
                Message::CommandLine(CommandLineMsg::Submit)
            }
            // Types into the command line without submitting, as the
            // keyboard does, so the suggestion list follows the text.
            "command_type" => Message::CommandInput(req["value"].as_str().unwrap_or("").into()),
            // Show a layout (or "Model"), as clicking its tab does.
            // A name with no layout would become the current layout.
            "layout_switch" => {
                let name = sheets::canonical_layout_name(
                    &self.tabs[self.active_tab].scene,
                    string(req, "value")?,
                )?;
                Message::Layout(LayoutMsg::Switch(name))
            }
            // The open right-click menu turns into its editor.
            "context_menu_customize" => {
                Message::ContextMenu(ContextMenuMsg::Pick(crate::ui::popup::context_menu::MenuAction::Customize))
            }
            "close_document" => Message::Tab(TabMsg::Close(self.tabs[self.active_tab].id)),
            "toggle_properties" => Message::Panels(PanelsMsg::ToggleProperties),
            "toggle_layers" => Message::Panels(PanelsMsg::ToggleLayers),
            "toggle_grid" => Message::StatusBar(StatusBarMsg::ToggleGrid),
            "toggle_snap" => Message::StatusBar(StatusBarMsg::ToggleSnapEnabled),
            "drafting_settings" => Message::StatusBar(StatusBarMsg::ToggleSnapPopup),
            "toggle_ortho" => Message::StatusBar(StatusBarMsg::ToggleOrtho),
            // One Esc key press, as the keyboard gives it: a command that
            // steps back on Esc (a sub-prompt) stays active.
            "command_escape" => Message::CommandLine(CommandLineMsg::Escape),
            "view_home" => Message::ViewCube(ViewCubeMsg::Home),
            "zoom_extents" => return Ok(Some(UiStep::Done(self.dispatch_command("ZOOM EXTENTS")))),
            "undo" => Message::History(HistoryMsg::Undo),
            "redo" => Message::History(HistoryMsg::Redo),
            _ => return Ok(None),
        };
        Ok(Some(UiStep::Send(Box::new(msg))))
    }
}
