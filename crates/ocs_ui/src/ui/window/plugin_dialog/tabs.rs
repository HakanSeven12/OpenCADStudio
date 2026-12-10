//! A plugin's tab strip (API v57): tab buttons over pages, the selected
//! tab's page shown, drawn the way the host's own tabbed windows draw theirs.

use iced::widget::{button, column, container, row, text};
use iced::{Background, Border, Element, Fill, Theme};

use super::*;

impl<'a> FormControlView<'a> {
    /// The tab strip `id`: one button per label, the selected one in the
    /// primary colour, and the selected tab's page under them. Picking a tab
    /// sends a choice selection, so the plugin hears it like a radio group.
    pub(super) fn tabs(
        &self,
        id: &'a str,
        labels: &'a [String],
        pages: &'a [DialogControl],
        default_index: usize,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let selected = self.choice_values.get(id).copied().unwrap_or(default_index);
        let mut strip = row![].spacing(2);
        for (index, label) in labels.iter().enumerate() {
            let mut tab = button(text(label.as_str()).size(12))
                .padding([4, 10])
                .style(tab_style(index == selected));
            if !is_disabled {
                tab = tab.on_press(self.select_tab(id, index, label));
            }
            strip = strip.push(tab);
        }
        let page: Element<'a, Message> = match pages.get(selected) {
            Some(page) => self.view_control_inner(page, is_disabled),
            None => column![].into(),
        };
        column![
            strip,
            container(page)
                .padding(8)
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

    /// The message picking tab `index` of strip `id` sends, from a dialog or
    /// a form panel.
    fn select_tab(&self, id: &str, index: usize, label: &str) -> Message {
        match self.panel_id {
            Some(panel) => Message::PluginPanel(PluginPanelMsg::ChoiceSelect(
                panel.to_string(),
                id.to_string(),
                index,
                label.to_string(),
            )),
            None => Message::PluginDialog(PluginDialogMsg::ChoiceSelect(id.to_string(), index)),
        }
    }
}

/// A tab button: the selected tab in the primary colour, the others on the
/// weak background, darker while hovered; rounded on top only.
pub(crate) fn tab_style(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme: &Theme, status| {
        let palette = theme.palette();
        let pair = match (selected, status) {
            (true, _) => palette.primary.strong,
            (false, button::Status::Hovered | button::Status::Pressed) => palette.background.strong,
            _ => palette.background.weak,
        };
        button::Style {
            background: Some(Background::Color(pair.color)),
            text_color: pair.text,
            border: Border {
                color: palette.background.neutral.color,
                width: 1.0,
                radius: iced::border::Radius {
                    top_left: 4.0,
                    top_right: 4.0,
                    bottom_right: 0.0,
                    bottom_left: 0.0,
                },
            },
            ..Default::default()
        }
    }
}
