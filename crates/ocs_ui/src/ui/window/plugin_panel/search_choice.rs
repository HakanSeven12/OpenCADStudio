//! A palette panel's dropdown the user filters by typing (API v60).

use super::*;

impl PluginPanelState {
    /// The dropdown `id` as a searchable grid row, if the plugin made it one.
    pub(super) fn palette_search_choice<'a>(
        &'a self,
        id: &str,
        label: &str,
        is_disabled: bool,
    ) -> Option<Element<'a, Message>> {
        let selected = self.choice_values.get(id).copied().unwrap_or(0);
        let panel = self.def.id.clone();
        let cid = id.to_string();
        let field = search_field(
            &self.search_choices,
            id,
            self.hint(id),
            selected,
            is_disabled,
            self.marks.is_invalid(id),
            move |opt| {
                Message::PluginPanel(PluginPanelMsg::ChoiceSelect(
                    panel.clone(),
                    cid.clone(),
                    opt.index,
                    opt.label,
                ))
            },
        )?;
        let arrow = container(crate::ui::icons::themed_arrow_down(km::CARET))
            .align_right(Fill)
            .center_y(Fill)
            .padding(Padding::ZERO.right(km::CELL_PAD_X));
        let field = field
            .size(ui_text::UI)
            .line_height(ui_text::line())
            .padding(kit::FIELD_PAD.right(2.0 * km::CELL_PAD_X + km::CARET));
        Some(grid_row(label, iced::widget::stack![field, arrow]))
    }
}
