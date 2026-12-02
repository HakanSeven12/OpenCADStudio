//! How the application handles `ToolWindowFrameMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ToolWindowFrameMsg;

impl OpenCADStudio {
    pub(super) fn update_tool_window_frame(&mut self, msg: ToolWindowFrameMsg) -> Task<Message> {
        match msg {
            ToolWindowFrameMsg::Grab(kind) => {
                self.windows.keyboard_tool = Some(kind);
                self.on_tool_grab(kind, false)
            }
            ToolWindowFrameMsg::ResizeGrab(kind) => self.on_tool_grab(kind, true),
            ToolWindowFrameMsg::DragMove(point) => self.on_tool_drag_move(point),
            ToolWindowFrameMsg::DragRelease => self.on_tool_drag_release(),
            ToolWindowFrameMsg::Raise(kind) => {
                self.windows.keyboard_tool = Some(kind);
                self.raise_tool(kind)
            }
        }
    }
}
