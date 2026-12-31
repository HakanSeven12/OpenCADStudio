//! The value controls of a palette-style dock panel as rows of the Properties
//! grid.

use super::*;

impl PluginPanelState {
    /// A date field with its calendar as a grid row.
    pub(super) fn grid_date<'a>(
        &'a self,
        id: &'a str,
        label: &str,
        format: &'a str,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        use crate::ui::window::date_field::{calendar_button, with_calendar};
        let panel_id = self.def.id.clone();
        let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
        let pid = panel_id.clone();
        let cid = id.to_string();
        let input = grid_field(current, self.hint(id), is_disabled, self.marks.is_invalid(id), submit(&panel_id, id), move |val| {
            Message::PluginPanel(PluginPanelMsg::TextChange(pid.clone(), cid.clone(), val))
        });
        let shown = self
            .open_calendar
            .as_ref()
            .filter(|(open, _, _)| open == id)
            .map(|(_, year, month)| (*year, *month));
        let pid = panel_id.clone();
        let cid = id.to_string();
        let on_date = move |msg| Message::PluginPanel(PluginPanelMsg::Date(pid.clone(), cid.clone(), msg));
        let field = row![input, calendar_button(is_disabled, &on_date)]
            .align_y(iced::Alignment::Center)
            .into();
        grid_row(label, with_calendar(field, format, current, shown, on_date))
    }

    /// A dropdown as a grid row.
    pub(super) fn grid_choice<'a>(
        &'a self,
        id: &'a str,
        label: &str,
        options: &'a [String],
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let panel_id = self.def.id.clone();
        if let Some(search) = self.palette_search_choice(id, label, is_disabled) {
            return search;
        }
        let current_idx = self.choice_values.get(id).copied().unwrap_or(0);
        let effective_options = self.dynamic_choice_options.get(id).map_or(options, Vec::as_slice);
        let choice_opts: Vec<ChoiceOption> = effective_options
            .iter()
            .enumerate()
            .map(|(i, opt)| ChoiceOption {
                index: i,
                label: opt.clone(),
            })
            .collect();
        let selected = choice_opts.get(current_idx).cloned();
        let pid = panel_id.clone();
        let cid = id.to_string();

        let mut picker = pick_list(selected, choice_opts, |opt| opt.label.clone())
            .text_size(ui_text::UI)
            .padding(kit::FIELD_PAD)
            .style(marked_pick_list(kit::pick_list_style, self.marks.is_invalid(id)))
            .menu_style(kit::pick_menu_style)
            .width(Fill);
        if !is_disabled {
            picker = picker.on_select(move |opt| {
                Message::PluginPanel(PluginPanelMsg::ChoiceSelect(
                    pid.clone(),
                    cid.clone(),
                    opt.index,
                    opt.label.clone(),
                ))
            });
        }
        grid_row(label, picker)
    }

    /// A colour as a grid row: its swatch and its RGB values.
    pub(super) fn grid_color<'a>(&'a self, id: &'a str, label: &str) -> Element<'a, Message> {
        let rgb = self.color_values.get(id).copied().unwrap_or([255, 0, 0]);
        let color_preview = container(Space::new().width(km::ROW_ICON).height(km::CHECK))
            .style(move |theme: &Theme| container::Style {
                background: Some(iced::Background::Color(iced::Color::from_rgb8(
                    rgb[0], rgb[1], rgb[2],
                ))),
                border: iced::Border {
                    color: chrome::border(theme),
                    width: km::line(),
                    radius: 0.0.into(),
                },
                ..Default::default()
            });
        grid_row(
            label,
            value_box(
                row![
                    color_preview,
                    kit::value_text(
                        format!("RGB({}, {}, {})", rgb[0], rgb[1], rgb[2]),
                        false
                    )
                ]
                .spacing(km::TOOL_GAP)
                .align_y(iced::Alignment::Center),
            ),
        )
    }

    /// A file or folder path as a grid row, with a button that picks one.
    pub(super) fn grid_path<'a>(&'a self, id: &'a str, label: &str, is_disabled: bool) -> Element<'a, Message> {
        let panel_id = self.def.id.clone();
        let current = self.file_values.get(id).map(|s| s.as_str()).unwrap_or("");
        let pid = panel_id.clone();
        let cid = id.to_string();
        let cid_for_pick = id.to_string();
        let input = grid_field(current, self.hint(id), is_disabled, self.marks.is_invalid(id), submit(&panel_id, id), move |val| {
            Message::PluginPanel(PluginPanelMsg::FileTextChange(pid.clone(), cid.clone(), val))
        });
        let browse_btn = button(
            container(
                text(crate::tr!("plugin-dialog", "browse"))
                    .size(ui_text::UI)
                    .line_height(ui_text::line()),
            )
            .center_y(Fill),
        )
        .on_press_maybe(
            (!is_disabled)
                .then(|| Message::PluginPanel(PluginPanelMsg::FilePick(panel_id.clone(), cid_for_pick))),
        )
        .style(kit::cell_button_style)
        .height(Length::Fixed(km::ROW_H))
        .padding([0.0, km::CELL_PAD_X]);
        grid_row(
            label,
            row![input, browse_btn].align_y(iced::Alignment::Center),
        )
    }
}
