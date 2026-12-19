//! A plugin's popup (API v79) in a palette-style dock panel.

use iced::widget::column;
use iced::Element;

use super::*;
use crate::ui::window::plugin_dialog::popup;

impl PluginPanelState {
    /// The popup `id`: its first control in place, the others in a popup
    /// under it while it is open.
    pub(super) fn palette_popup<'a>(
        &'a self,
        id: &'a str,
        controls: &'a [DialogControl],
        width: Option<f32>,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let Some((trigger, content)) = controls.split_first() else {
            return column![].into();
        };
        let trigger = self.view_field_item(trigger, is_disabled);
        let open = !is_disabled && self.bool_values.get(id).copied().unwrap_or(false);
        let content = content
            .iter()
            .map(|control| self.view_field_item(control, is_disabled))
            .collect();
        let panel = self.def.id.clone();
        let id = id.to_string();
        popup(trigger, content, open, width, move |open| {
            Message::PluginPanel(PluginPanelMsg::BoolToggle(panel.clone(), id.clone(), open))
        })
    }
}
