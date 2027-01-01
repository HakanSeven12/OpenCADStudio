//! The controls of a palette-style dock panel, one function each.

use super::*;
use iced::widget::column;

impl PluginPanelState {
    /// A drawing made of the items the plugin sent last.
    pub(super) fn palette_sketch<'a>(
        &'a self,
        id: &'a str,
        size: (f32, f32),
        items: &'a [SketchItem],
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let (width, height) = size;
        let picture = sketch_view(self.sketches.get(id).map_or(items, Vec::as_slice), width, height);
        let on = self.def.pointer.get(id).copied().filter(|_| !is_disabled);
        container(preview(
            Some(&self.def.id),
            id,
            on,
            picture,
            Units::Marks(width),
        ))
        .padding([4.0, km::CELL_PAD_X])
        .into()
    }

    /// A line of muted text; a label shows the text the plugin last gave it.
    pub(super) fn palette_label<'a>(
        &'a self,
        control: &'a DialogControl,
        msg: &'a str,
        align_h: Option<HorizontalAlign>,
    ) -> Element<'a, Message> {
        let display_msg = control
            .id()
            .and_then(|id| self.text_values.get(id))
            .map_or(msg, String::as_str);
        let mut t = text(display_msg)
            .size(ui_text::UI)
            .line_height(ui_text::line())
            .style(|theme: &Theme| text::Style {
                color: Some(chrome::muted(theme)),
            });
        if let Some(h) = align_h {
            match h {
                HorizontalAlign::Left => {
                    t = t.align_x(iced::alignment::Horizontal::Left);
                }
                HorizontalAlign::Center => {
                    t = t.align_x(iced::alignment::Horizontal::Center);
                }
                HorizontalAlign::Right => {
                    t = t.align_x(iced::alignment::Horizontal::Right);
                }
            }
            container(t).width(Fill).into()
        } else {
            t.into()
        }
    }

    /// A picture whose parts can be pointed at.
    pub(super) fn palette_svg<'a>(
        &'a self,
        id: &'a str,
        height: Option<f32>,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let image = self.svg_handles.get(id);
        let picture = svg_image(image, height);
        let Some(image) = image else { return picture };
        let on = self.def.pointer.get(id).copied().filter(|_| !is_disabled);
        preview(
            Some(&self.def.id),
            id,
            on,
            picture,
            Units::Parts(image.clone()),
        )
    }

    /// A picture that is a button, over its label if it has one.
    pub(super) fn image_button<'a>(
        &'a self,
        id: &'a str,
        label: Option<&'a str>,
        height: Option<f32>,
        action: &Option<String>,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let panel_id = self.def.id.clone();
        let pid = panel_id.clone();
        let cid = id.to_string();
        let act = action.clone();
        let img = svg_image(self.svg_handles.get(id), Some(height.unwrap_or(km::TOOL_H)));
        let content: Element<'a, Message> = if let Some(lbl) =
            label.filter(|s| !s.is_empty())
        {
            column![img, text(lbl).size(ui_text::UI).line_height(ui_text::line())]
                .spacing(km::TOOL_GAP)
                .align_x(iced::Alignment::Center)
                .into()
        } else {
            img
        };
        let mut btn = button(content)
            .style(kit::text_button_style(false))
            .padding([0.0, km::MENU_PAD_X]);
        if !is_disabled {
            btn = btn.on_press(Message::PluginPanel(PluginPanelMsg::ButtonClick(
                pid, cid, act,
            )));
        }
        btn.into()
    }

    /// Radio buttons in a line or one under another, under their label.
    pub(super) fn radio_group<'a>(
        &'a self,
        id: &'a str,
        label: &'a str,
        options: &'a [String],
        horizontal: bool,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let panel_id = self.def.id.clone();
        let current_idx = self.choice_values.get(id).copied().unwrap_or(0);
        let effective_options = self.dynamic_choice_options.get(id).map_or(options, Vec::as_slice);
        let make_radio = |idx: usize, opt: &'a String| {
            let pid = panel_id.clone();
            let cid = id.to_string();
            let opt_label = opt.clone();
            form_radio(opt.as_str(), idx, Some(current_idx), move |selected_idx| {
                if is_disabled {
                    Message::Noop
                } else {
                    Message::PluginPanel(PluginPanelMsg::ChoiceSelect(
                        pid.clone(),
                        cid.clone(),
                        selected_idx,
                        opt_label.clone(),
                    ))
                }
            })
        };
        let group: Element<'a, Message> = if horizontal {
            let mut r = row![].spacing(km::TOOL_GAP).align_y(iced::Alignment::Center);
            for (idx, opt) in effective_options.iter().enumerate() {
                r = r.push(make_radio(idx, opt));
            }
            r.into()
        } else {
            let mut c = column![].spacing(km::TOOL_GAP);
            for (idx, opt) in effective_options.iter().enumerate() {
                c = c.push(make_radio(idx, opt));
            }
            c.into()
        };
        if label.is_empty() {
            group
        } else {
            column![kit::value_text(label, false), group]
                .spacing(km::TOOL_GAP)
                .width(Fill)
                .into()
        }
    }

    /// A list to pick a row or rows from, under its label.
    pub(super) fn list_box<'a>(&'a self, list: ListBox<'a>, is_disabled: bool) -> Element<'a, Message> {
        let ListBox { id, label, options, multi_select, height } = list;
        let panel_id = self.def.id.clone();
        let effective_options = self.dynamic_choice_options.get(id).map_or(options, Vec::as_slice);
        let single_idx = self.choice_values.get(id).copied();
        let multi_sel = self.multi_choice_values.get(id);
        let mut list_col = column![].width(Fill);
        let owner = self.def.id.as_str();
        let by_row = self.marks.tips_by_row(id);
        for (idx, opt) in effective_options.iter().enumerate() {
            let is_selected = if multi_select {
                multi_sel.is_some_and(|v| v.contains(&idx))
            } else {
                single_idx == Some(idx)
            };
            let pid = panel_id.clone();
            let cid = id.to_string();
            let row_id = ocs_plugin_api::dialog::list_row_id(id, idx);
            if let Some(node) = self.list_trees.get(id).and_then(|rows| rows.get(idx)) {
                let message = |kind: fn(String, String, usize) -> PluginPanelMsg| {
                    Message::PluginPanel(kind(pid.clone(), cid.clone(), idx))
                };
                let enabled = !is_disabled && !self.disabled_controls.contains(&row_id);
                list_col = list_col.push(self.marks.row(owner, id, idx, by_row, list_tree_row(
                    opt,
                    *node,
                    self.row_colors.get(&row_id),
                    self.marks.is_italic(&row_id),
                    is_selected,
                    enabled.then(|| {
                        (message(PluginPanelMsg::ListSelect), message(PluginPanelMsg::ListRightClick))
                    }),
                    (!is_disabled).then(|| message(PluginPanelMsg::ListToggle)),
                )));
                continue;
            }
            let content = list_row_content(
                text(opt.as_str())
                    .size(ui_text::UI)
                    .line_height(ui_text::line())
                    .font(row_font(self.marks.is_italic(&row_id))),
                self.row_colors.get(&row_id),
            );
            let mut item_btn = button(
                container(content)
                    .center_y(Fill)
                    .width(Fill),
            )
            // The picked row shows as such while its list is off, too.
            .style(move |theme, status| {
                let mut style = kit::text_button_style(is_selected)(theme, status);
                if is_selected && matches!(status, button::Status::Disabled) {
                    style.background = Some(crate::ui::style::chrome::accent(theme).into());
                }
                style
            })
            .height(Length::Fixed(km::ROW_H))
            .padding([0.0, km::CELL_PAD_X])
            .width(Fill);
            let row_disabled = self.disabled_controls.contains(&row_id);
            if is_disabled || row_disabled {
                list_col = list_col.push(self.marks.row(owner, id, idx, by_row, item_btn));
                continue;
            }
            item_btn = item_btn.on_press(Message::PluginPanel(
                PluginPanelMsg::ListSelect(pid.clone(), cid.clone(), idx),
            ));
            list_col = list_col.push(self.marks.row(owner, id, idx, by_row, iced::widget::mouse_area(item_btn).on_right_press(
                Message::PluginPanel(PluginPanelMsg::ListRightClick(pid, cid, idx)),
            )));
        }
        let box_h = height
            .filter(|h| h.is_finite())
            .unwrap_or(TABLE_MAX_HEIGHT_PX / 3.0)
            .clamp(km::ROW_H * 2.0, TABLE_MAX_HEIGHT_PX);
        let fills = self.def.fill_height(id).is_some();
        let (box_h, outer_h) = if fills { (Fill, Fill) } else { (Length::Fixed(box_h), Length::Shrink) };
        let list_box = container(Marks::list(owner, id, list_col).height(box_h))
            .width(Fill)
            .height(outer_h)
            .style(|theme: &Theme| container::Style {
                background: Some(iced::Background::Color(chrome::surface(theme))),
                border: iced::Border {
                    color: chrome::border(theme),
                    width: km::line(),
                    radius: 0.0.into(),
                },
                ..Default::default()
            });
        if label.is_empty() {
            list_box.into()
        } else {
            column![self.marks.tipped(by_row, id, id, kit::value_text(label, false)), list_box]
                .spacing(km::TOOL_GAP)
                .width(Fill)
                .height(outer_h)
                .into()
        }
    }

    /// Controls side by side.
    pub(super) fn control_row<'a>(
        &'a self,
        controls: &'a [DialogControl],
        align_h: Option<HorizontalAlign>,
        align_v: Option<VerticalAlign>,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let mut row_el = row![].spacing(km::TOOL_GAP);
        match align_v {
            Some(VerticalAlign::Top) => {
                row_el = row_el.align_y(iced::alignment::Vertical::Top);
            }
            Some(VerticalAlign::Middle) => {
                row_el = row_el.align_y(iced::alignment::Vertical::Center);
            }
            Some(VerticalAlign::Bottom) => {
                row_el = row_el.align_y(iced::alignment::Vertical::Bottom);
            }
            None => {
                row_el = row_el.align_y(iced::Alignment::Center);
            }
        }
        for c in controls {
            if c.id().is_some_and(|id| self.hidden_controls.contains(id)) {
                continue;
            }
            row_el = row_el.push(self.view_control_inner(c, is_disabled));
        }
        match align_h {
            Some(HorizontalAlign::Left) => container(row_el)
                .width(Fill)
                .align_x(iced::alignment::Horizontal::Left)
                .into(),
            Some(HorizontalAlign::Center) => container(row_el)
                .width(Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .into(),
            Some(HorizontalAlign::Right) => container(row_el)
                .width(Fill)
                .align_x(iced::alignment::Horizontal::Right)
                .into(),
            None => row_el.width(Fill).into(),
        }
    }

    /// Controls one under another.
    pub(super) fn control_column<'a>(
        &'a self,
        controls: &'a [DialogControl],
        align_h: Option<HorizontalAlign>,
        align_v: Option<VerticalAlign>,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let mut col_el = stacked(controls, &self.hidden_controls, km::TOOL_GAP, |c| {
            self.in_stack(controls, c, self.view_control_inner(c, is_disabled))
        });
        match align_h {
            Some(HorizontalAlign::Left) => {
                col_el = col_el.align_x(iced::alignment::Horizontal::Left);
            }
            Some(HorizontalAlign::Center) => {
                col_el = col_el.align_x(iced::alignment::Horizontal::Center);
            }
            Some(HorizontalAlign::Right) => {
                col_el = col_el.align_x(iced::alignment::Horizontal::Right);
            }
            None => {}
        }
        match align_v {
            Some(VerticalAlign::Top) => container(col_el)
                .height(Fill)
                .align_y(iced::alignment::Vertical::Top)
                .into(),
            Some(VerticalAlign::Middle) => container(col_el)
                .height(Fill)
                .align_y(iced::alignment::Vertical::Center)
                .into(),
            Some(VerticalAlign::Bottom) => container(col_el)
                .height(Fill)
                .align_y(iced::alignment::Vertical::Bottom)
                .into(),
            None => col_el.into(),
        }
    }

    /// Fields as grid rows: under a bar that folds them, or in a frame when they
    /// have no title.
    pub(super) fn field_group<'a>(
        &'a self,
        id: &'a str,
        title: Option<&String>,
        controls: &'a [DialogControl],
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let panel_id = self.def.id.clone();
        let mut group_col = column![].width(Fill);
        let is_collapsed = self.collapsed_sections.contains(id);
        if let Some(t) = title {
            group_col = group_col.push(kit::category_bar(
                t.clone(),
                is_collapsed,
                Message::PluginPanel(PluginPanelMsg::SectionToggle(panel_id.clone(), id.to_string())),
            ));
        }
        if !is_collapsed {
            for c in controls {
                if c.id().is_some_and(|cid| self.hidden_controls.contains(cid)) {
                    continue;
                }
                let view = self.view_field_item(c, is_disabled);
                group_col = group_col.push(self.in_stack(controls, c, view));
            }
        }
        let is_empty = is_collapsed || self.first_shown(controls).is_none();
        if title.is_some() || is_empty {
            return group_col.into();
        }
        container(group_col)
            .padding(GROUP_INSET + km::line())
            .width(Fill)
            .style(|theme: &Theme| container::Style {
                border: iced::Border {
                    color: chrome::surface_raised(theme),
                    width: km::line(),
                    radius: 0.0.into(),
                },
                ..Default::default()
            })
            .into()
    }

    /// A button over the width of the panel, or as wide as the plugin says.
    pub(super) fn palette_button<'a>(
        &'a self,
        shown: PaletteButton<'a>,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let PaletteButton { id, label, action, primary, align_h, width } = shown;
        let panel_id = self.def.id.clone();
        let pid = panel_id.clone();
        let cid = id.to_string();
        let act = action.clone();
        let mut label_txt = kit::one_line(text(label))
            .size(ui_text::UI)
            .line_height(ui_text::line());
        if let Some(h) = align_h {
            match h {
                HorizontalAlign::Left => {
                    label_txt = label_txt.align_x(iced::alignment::Horizontal::Left);
                }
                HorizontalAlign::Center => {
                    label_txt = label_txt.align_x(iced::alignment::Horizontal::Center);
                }
                HorizontalAlign::Right => {
                    label_txt = label_txt.align_x(iced::alignment::Horizontal::Right);
                }
            }
        } else {
            label_txt = label_txt.align_x(iced::Center);
        }
        let mut btn = button(container(label_txt.width(Fill)).center_y(Fill))
            .style(kit::text_button_style(primary))
            .height(Length::Fixed(if primary { PRIMARY_H } else { BUTTON_H }))
            .padding([0.0, km::MENU_PAD_X]);
        if !is_disabled {
            btn = btn.on_press(Message::PluginPanel(PluginPanelMsg::ButtonClick(pid, cid, act)));
        }
        if let Some(w) = width {
            btn = btn.width(Length::Fixed(w));
        } else {
            btn = btn.width(Fill);
        }
        btn.into()
    }
}

/// A list box as its control describes it.
pub(super) struct ListBox<'a> {
    pub(super) id: &'a str,
    pub(super) label: &'a str,
    pub(super) options: &'a [String],
    pub(super) multi_select: bool,
    pub(super) height: Option<f32>,
}

/// A button as its control describes it.
pub(super) struct PaletteButton<'a> {
    pub(super) id: &'a str,
    pub(super) label: &'a str,
    pub(super) action: &'a Option<String>,
    /// In the palette's accent.
    pub(super) primary: bool,
    pub(super) align_h: Option<HorizontalAlign>,
    pub(super) width: Option<f32>,
}
