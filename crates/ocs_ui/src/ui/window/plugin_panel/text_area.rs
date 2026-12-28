//! A palette panel's text field of several lines (API v62).

use iced::widget::{column, container, text};

use super::*;

impl PluginPanelState {
    /// A text area under its label, the full width of the grid: a grid
    /// row is one line tall.
    pub(super) fn palette_text_area<'a>(
        &'a self,
        id: &str,
        label: &str,
        lines: u16,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let panel = self.def.id.clone();
        let cid = id.to_string();
        let field = text_area_field(
            &self.text_areas,
            id,
            self.hint(id),
            lines,
            is_disabled,
            self.marks.is_invalid(id),
            move |action| {
                Message::PluginPanel(PluginPanelMsg::TextAreaAction(
                    panel.clone(),
                    cid.clone(),
                    action,
                ))
            },
        );
        let label = container(
            text(label.to_string())
                .size(ui_text::UI)
                .line_height(ui_text::line()),
        )
        .padding([4.0, km::CELL_PAD_X]);
        match field {
            Some(field) => column![label, container(field).padding([0.0, km::CELL_PAD_X])]
                .spacing(2)
                .width(Fill)
                .into(),
            None => label.into(),
        }
    }
}
