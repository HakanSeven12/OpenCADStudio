//! A plugin's tab strip (API v57) in a palette-style dock panel.

use iced::widget::{button, column, container, row, text};
use iced::{Border, Element, Fill, Theme};

use super::*;
use crate::ui::window::plugin_dialog::tab_style;

impl PluginPanelState {
    /// The tab strip `id`: one button per label, the selected one in the
    /// primary colour, and the selected tab's page under them. Picking a tab
    /// sends a choice selection, so the plugin hears it like a radio group.
    pub(super) fn palette_tabs<'a>(
        &'a self,
        id: &'a str,
        labels: &'a [String],
        pages: &'a [DialogControl],
        default_index: usize,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let selected = self.choice_values.get(id).copied().unwrap_or(default_index);
        let mut strip = row![].spacing(2);
        for (index, label) in labels.iter().enumerate() {
            let mut tab = button(text(label.as_str()).size(ui_text::UI))
                .padding([3, 8])
                .style(tab_style(index == selected));
            if !is_disabled {
                tab = tab.on_press(Message::PluginPanel(PluginPanelMsg::ChoiceSelect(
                    self.def.id.clone(),
                    id.to_string(),
                    index,
                    label.clone(),
                )));
            }
            strip = strip.push(tab);
        }
        let page: Element<'a, Message> = match pages.get(selected) {
            Some(page) => self.view_field_item(page, is_disabled),
            None => column![].into(),
        };
        column![
            strip,
            container(page)
                .width(Fill)
                .style(|theme: &Theme| container::Style {
                    border: Border {
                        color: theme.palette().background.neutral.color,
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                }),
        ]
        .width(Fill)
        .into()
    }
}
