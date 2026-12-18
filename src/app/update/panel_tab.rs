//! Tab and Shift+Tab step through the controls of the panel pressed last. With
//! no such panel, Tab stays the Dynamic Input key. (Properties applies its
//! fields with a Tab of its own, see `prop_tab`.)

use crate::app::{Message, OpenCADStudio};
use crate::ui::dock::{DockMsg, PanelId};
use crate::ui::panel_focus::{find_focus, panel_focus_id, PanelFocus};
use crate::ui::properties::PropMsg;
use crate::ui::window::shortcuts::ShortcutMsg;
use iced::Task;

impl OpenCADStudio {
    /// Tab or Shift+Tab for the panel pressed last. `None` leaves the key to
    /// the drawing, at once: only a panel has to ask where the focus is, so
    /// that typing in Dynamic Input never waits for an answer.
    pub(super) fn panel_tab(&mut self, msg: &Message) -> Option<Task<Message>> {
        let Message::Shortcut(ShortcutMsg::Pressed(key)) = msg else {
            return None;
        };
        if !matches!(key.as_str(), "TAB" | "SHIFT+TAB") {
            return None;
        }
        let forward = key == "TAB";
        let panel = self.windows.keyboard_panel?;
        if !self.dock_panel_visible(panel) || !self.dock_panel_on_screen(panel) {
            self.windows.keyboard_panel = None;
            return None;
        }
        Some(find_focus(panel).map(move |focus| {
            Message::Dock(DockMsg::PanelTab {
                panel,
                forward,
                focus,
            })
        }))
    }

    /// Steps in `panel`, or gives the key to the drawing: the command line
    /// took the focus since the press, or a running command waits for input
    /// and no control of the panel has the focus.
    pub(in crate::app) fn on_panel_tab(
        &mut self,
        panel: PanelId,
        forward: bool,
        focus: PanelFocus,
    ) -> Task<Message> {
        let step = match focus {
            PanelFocus::Inside => true,
            PanelFocus::Elsewhere => false,
            PanelFocus::Nowhere => self.tabs[self.active_tab].active_cmd.is_none(),
        };
        if step {
            return self.panel_focus_step(panel, forward);
        }
        // Cleared first, so the key does not come back here.
        self.windows.keyboard_panel = None;
        let key = if forward { "TAB" } else { "SHIFT+TAB" };
        self.update(Message::Shortcut(ShortcutMsg::Pressed(key.into())))
    }

    /// Moves the focus to the next (or previous) control of `panel`. The field
    /// it leaves applies what was typed, as after a click elsewhere.
    pub(in crate::app) fn panel_focus_step(&self, panel: PanelId, forward: bool) -> Task<Message> {
        crate::ui::modal::focus_step(panel_focus_id(panel), forward)
            .chain(Task::done(Message::Prop(PropMsg::FocusMoved)))
    }
}
