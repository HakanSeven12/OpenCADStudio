//! App side of the Assistant pallet: the ASSISTANT command, its messages and
//! its place in the dock. The pallet itself lives in
//! [`crate::ui::window::assistant`].

use iced::{Element, Task};

use super::{Message, OpenCADStudio};
use crate::ui::dock::PanelId;
use crate::ui::window::assistant::{AssistantMsg, INPUT_ID};

impl OpenCADStudio {
    pub(in crate::app) fn assistant_view<'a>(
        &'a self,
        width: f32,
        chrome: crate::ui::dock::Chrome,
    ) -> Element<'a, Message> {
        let tab = &self.tabs[self.active_tab];
        let drawing = tab.tab_display_name();
        let path = tab
            .current_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let mcp = crate::ui::window::assistant::McpStatus {
            enabled: self.control.enabled,
            connected: self.control.enabled
                && (self.control.automation_seen || super::control::active_connections() > 0),
            busy: self.control_busy(),
            drawing: &drawing,
            path: &path,
        };
        crate::ui::window::assistant::view(
            &self.palettes.assistant,
            mcp,
            &self.theme.active_theme,
            width,
            chrome,
        )
    }

    pub(in crate::app) fn on_assistant(&mut self, msg: AssistantMsg) -> Task<Message> {
        self.palettes.assistant.update(msg)
    }

    /// ASSISTANT: show the pallet (docked on the right the first time)
    /// with its input focused, or close it when it is showing.
    pub(in crate::app) fn toggle_assistant(&mut self) -> Task<Message> {
        if self.dock_panel_visible(PanelId::Assistant) {
            return self.on_dock(crate::ui::dock::DockMsg::Close(PanelId::Assistant));
        }
        self.palettes.assistant.opened();
        self.dock_open_at_default(PanelId::Assistant);
        self.save_config();
        iced::widget::operation::focus(iced::widget::Id::new(INPUT_ID))
    }
}
