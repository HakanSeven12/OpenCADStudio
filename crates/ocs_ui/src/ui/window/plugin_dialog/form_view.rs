//! The form-style renderer of plugin controls, shared by modal dialogs and
//! form-style dock panels.

use iced::widget::{
    Space, button, checkbox, column, container, mouse_area, pick_list, row, rule, scrollable,
    slider, text, text_input,
};

use super::*;
use crate::ui::kit;

/// Keep the stripe inside the button so its full width remains clickable.
/// Unmarked rows keep the original label and the theme's text colour.
pub(crate) fn list_row_content<'a>(
    label: impl Into<Element<'a, Message>>,
    accent: Option<&[u8; 3]>,
) -> Element<'a, Message> {
    let label: Element<'a, Message> = label.into();
    let Some(&[r, g, b]) = accent else {
        return label;
    };
    let stripe = container(Space::new().width(4).height(12))
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(iced::Color::from_rgb8(r, g, b))),
            ..Default::default()
        });
    row![stripe, label]
        .spacing(5)
        .align_y(iced::Alignment::Center)
        .into()
}

/// The font of a list row, upright or in italics (API v119).
pub(crate) fn row_font(italic: bool) -> iced::Font {
    let style = if italic { iced::font::Style::Italic } else { iced::font::Style::Normal };
    iced::Font { style, ..iced::Font::DEFAULT }
}

/// A list row shown as a row of a tree (API v90). `press` and `right` are
/// `None` on a disabled row, whose triangle still works.
pub(crate) fn list_tree_row<'a>(
    label: &str,
    node: ocs_plugin_api::dialog::ListTreeRow,
    accent: Option<&[u8; 3]>,
    italic: bool,
    selected: bool,
    press: Option<(Message, Message)>,
    toggle: Option<Message>,
) -> Element<'a, Message> {
    // Deeper rows stay in view in a narrow panel.
    const DEEPEST: u16 = 32;
    let mut row = crate::ui::kit::tree_row(label)
        .depth(node.depth.min(DEEPEST))
        .selected(selected)
        .italic(italic)
        .muted(press.is_none());
    row = match (node.expanded, toggle) {
        (Some(open), Some(toggle)) => row.fold(open, toggle),
        _ => row.caret_room(),
    };
    if accent.is_some() {
        row = row.icon(list_row_content(Space::new(), accent));
    }
    if let Some((left, right)) = press {
        row = row.on_press(left).on_right_press(right);
    }
    row.view()
}

/// Height cap of a long table's scroll box in a plugin dialog.
const TABLE_MAX_HEIGHT_PX: f32 = 420.0;
/// Tables up to this many rows take their natural height.
const TABLE_SHRINK_ROWS: usize = 14;

/// The message a text-like field of a dialog (`panel_id` `None`) or a
/// form panel sends for each edit.
fn text_change(panel_id: &Option<String>, id: &str) -> impl Fn(String) -> Message + Clone + 'static {
    let pid = panel_id.clone();
    let cid = id.to_string();
    move |val| match &pid {
        Some(p) => Message::PluginPanel(PluginPanelMsg::TextChange(p.clone(), cid.clone(), val)),
        None => Message::PluginDialog(PluginDialogMsg::TextChange(cid.clone(), val)),
    }
}

/// The message a path typed in a file or folder field sends.
fn file_text_change(panel_id: &Option<String>, id: &str) -> impl Fn(String) -> Message + Clone + 'static {
    let pid = panel_id.clone();
    let cid = id.to_string();
    move |val| match &pid {
        Some(p) => Message::PluginPanel(PluginPanelMsg::FileTextChange(p.clone(), cid.clone(), val)),
        None => Message::PluginDialog(PluginDialogMsg::FileTextChange(cid.clone(), val)),
    }
}

/// Enter in a table cell of a form panel stays in the cell, so that it does
/// not answer the command line. `None` in a dialog (`panel_id` `None`), which
/// lets no key through to the command line.
fn panel_keeps_enter(panel_id: &Option<String>, is_disabled: bool) -> Option<Message> {
    (panel_id.is_some() && !is_disabled).then_some(Message::Noop)
}

/// The message an edit of a table cell sends, from a dialog (`panel_id`
/// `None`) or a form panel.
fn table_cell_change(
    panel_id: &Option<String>,
    id: &str,
    row: usize,
    col: usize,
) -> impl Fn(String) -> Message + Clone + 'static {
    let pid = panel_id.clone();
    let tid = id.to_string();
    move |val| match &pid {
        Some(p) => Message::PluginPanel(PluginPanelMsg::TableCellChange(
            p.clone(),
            tid.clone(),
            row,
            col,
            val,
        )),
        None => Message::PluginDialog(PluginDialogMsg::TableCellChange(tid.clone(), row, col, val)),
    }
}

/// The message sent when the user chooses to copy a cell to its column.
fn table_fill_column(panel_id: &Option<String>, id: &str, row: usize, col: usize) -> Message {
    match panel_id {
        Some(p) => Message::PluginPanel(PluginPanelMsg::TableFillColumn(
            p.clone(),
            id.to_string(),
            row,
            col,
        )),
        None => Message::PluginDialog(PluginDialogMsg::TableFillColumn(id.to_string(), row, col)),
    }
}

/// The message a press on table row `row` sends (API v58), from a dialog
/// (`panel_id` `None`) or a form panel.
fn table_row_click(panel_id: &Option<String>, id: &str, row: usize) -> Message {
    match panel_id {
        Some(p) => Message::PluginPanel(PluginPanelMsg::TableRowClick(
            p.clone(),
            id.to_string(),
            row,
        )),
        None => Message::PluginDialog(PluginDialogMsg::TableRowClick(id.to_string(), row)),
    }
}

/// The value a table row press reports (API v58): the row's index in the
/// rows the plugin sent and its first cell, as a list box reports a row.
pub fn table_row_value(rows: Option<&Vec<Vec<String>>>, row: usize) -> Option<DialogValue> {
    let cells = rows?.get(row)?;
    Some(DialogValue::Choice {
        index: row,
        text: cells.first().cloned().unwrap_or_default(),
    })
}

/// Sets every row's cell in column `col` to the value of row `row`'s cell.
/// Nothing changes when that cell does not exist.
pub(crate) fn fill_table_column(rows: &mut [Vec<String>], row: usize, col: usize) {
    let Some(value) = rows.get(row).and_then(|r| r.get(col)).cloned() else {
        return;
    };
    for r in rows.iter_mut() {
        if let Some(cell) = r.get_mut(col) {
            cell.clone_from(&value);
        }
    }
}

/// One body cell of a plugin table by its column kind (API v55): `field`,
/// the renderer's text input, for a text column; the value alone for a
/// read-only one; a dropdown for a choice. Only the menu action sends `fill`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn typed_table_cell<'a>(
    kind: Option<&'a TableColumnKind>,
    value: &'a str,
    field: Element<'a, Message>,
    is_disabled: bool,
    text_size: f32,
    on_change: impl Fn(String) -> Message + 'a,
    fill: Message,
) -> Element<'a, Message> {
    let cell: Element<'a, Message> = match kind {
        Some(TableColumnKind::ReadOnly) => {
            return container(text(value).size(text_size))
                .padding([4, 6])
                .width(Fill)
                .into();
        }
        Some(TableColumnKind::Choice { options }) => {
            let mut picker = pick_list(Some(value.to_string()), options.as_slice(), String::clone)
                .padding([3, 6])
                .text_size(text_size)
                .width(Fill);
            if !is_disabled {
                picker = picker.on_select(on_change);
            }
            picker.into()
        }
        Some(TableColumnKind::Text) | None => field,
    };
    if is_disabled {
        cell
    } else {
        use crate::ui::kit::menu;
        iced_aw::ContextMenu::new(cell, move || {
            menu::view(vec![menu::Item::new(
                crate::t!("Copy to the whole column").into_owned(),
                fill.clone(),
            )])
        })
        .into()
    }
}

/// Shared form-style control renderer used by modal dialogs (`panel_id == None`)
/// and dockable side panels configured with `PanelStyle::Form` (`panel_id == Some(..)`).
pub struct FormControlView<'a> {
    pub panel_id: Option<&'a str>,
    pub text_values: &'a HashMap<String, String>,
    pub bool_values: &'a HashMap<String, bool>,
    pub choice_values: &'a HashMap<String, usize>,
    pub multi_choice_values: &'a HashMap<String, Vec<usize>>,
    pub color_values: &'a HashMap<String, [u8; 3]>,
    pub file_values: &'a HashMap<String, String>,
    pub table_values: &'a HashMap<String, Vec<Vec<String>>>,
    pub collapsed_sections: &'a HashSet<String>,
    pub disabled_controls: &'a HashSet<String>,
    pub row_colors: &'a HashMap<String, [u8; 3]>,
    pub list_trees: &'a HashMap<String, Vec<ocs_plugin_api::dialog::ListTreeRow>>,
    /// The panel whose lists may take the height it has left (api v91).
    pub panel_def: Option<&'a ocs_plugin_api::dialog::PanelDef>,
    /// The hint each empty text-entry control shows, by id (api v56).
    pub placeholders: &'a HashMap<String, String>,
    /// The tooltip of each control, by id (api v59).
    pub tooltips: &'a HashMap<String, String>,
    pub hidden_controls: &'a HashSet<String>,
    pub dynamic_choice_options: &'a HashMap<String, Vec<String>>,
    /// The searchable dropdowns' filter states (api v60).
    pub search_choices: &'a SearchChoices,
    /// The host pickers' name lists and open colour list (api v61).
    pub host_pickers: &'a HostPickers,
    /// The editor of each text area (api v62).
    pub text_areas: &'a TextAreas,
    /// The display sort of each sorted table (api v63).
    pub table_sorts: &'a TableSorts,
    /// The relative column widths of each table, by id (api v63).
    pub column_widths: &'a HashMap<String, Vec<u16>>,
    /// The tables the user may sort by a header click (api v63).
    pub sortable_tables: &'a [String],
    /// The drawings the plugin sent its sketches (api v64).
    pub sketches: &'a Sketches,
    /// The dialog's maps (api v95); a panel has none.
    pub maps: Option<&'a Maps>,
    /// The fields marked as wrong and the rows brought into view (api v103).
    pub marks: &'a Marks,
    /// The dialog's text fields that report Enter (api v94).
    pub submits: &'a [String],
    /// The numbers the wheel walks over in a text field, by id (api v97).
    pub steps: &'a HashMap<String, Vec<String>>,
    /// The previews that report the pointer, by id (api v114).
    pub pointer: &'a HashMap<String, PointerUse>,
    pub svg_handles: &'a HashMap<String, iced::widget::svg::Handle>,
    pub open_calendar: &'a crate::ui::window::date_field::OpenCalendar,
    /// The host-served projections of the panel's host-paged tables
    /// (api v51); `None` for a modal dialog, where the control is refused.
    pub host_tables: Option<&'a PluginPanelHostTables>,
}

/// The host-table projection map of a [`PluginPanelState`](crate::ui::window::plugin_panel::PluginPanelState).
pub type PluginPanelHostTables =
    HashMap<String, crate::ui::window::plugin_panel::HostTableViewState>;

impl<'a> FormControlView<'a> {
    fn pointer_use(&self, id: &str, is_disabled: bool) -> Option<PointerUse> {
        self.pointer.get(id).copied().filter(|_| !is_disabled)
    }

    /// The hint the empty text-entry control `id` shows; empty when none.
    pub(super) fn hint(&self, id: &str) -> &'a str {
        self.placeholders.get(id).map_or("", String::as_str)
    }

    /// The message Enter in the text field `id` sends: always one in a form
    /// panel, and in a dialog only when the plugin asked for it.
    fn submit(&self, id: &str, is_disabled: bool) -> Option<Message> {
        if is_disabled {
            return None;
        }
        if let Some(panel) = self.panel_id {
            return Some(crate::ui::window::plugin_panel::submit(panel, id));
        }
        self.submits
            .iter()
            .any(|field| field == id)
            .then(|| Message::PluginDialog(PluginDialogMsg::FieldSubmit(id.to_string())))
    }

    /// A date field: its text input and calendar button, the calendar under
    /// them while it is open.
    fn date_field(
        &self,
        id: &'a str,
        format: &'a str,
        input: iced::widget::TextInput<'a, Message>,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        use crate::ui::window::date_field::{calendar_button, with_calendar};
        let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
        let shown = self
            .open_calendar
            .as_ref()
            .filter(|(open, _, _)| open == id)
            .map(|(_, year, month)| (*year, *month));
        let pid = self.panel_id.map(str::to_string);
        let input = kit::undoing(input, current, (!is_disabled).then(|| text_change(&pid, id)));
        let cid = id.to_string();
        let on_date = move |msg| match &pid {
            Some(p) => Message::PluginPanel(PluginPanelMsg::Date(p.clone(), cid.clone(), msg)),
            None => Message::PluginDialog(PluginDialogMsg::Date(cid.clone(), msg)),
        };
        let field = row![input, calendar_button(is_disabled, &on_date)]
            .spacing(4)
            .align_y(iced::Alignment::Center)
            .into();
        with_calendar(field, format, current, shown, on_date)
    }

    pub(super) fn view_field_item_bare(
        &self,
        control: &'a DialogControl,
        parent_disabled: bool,
    ) -> Element<'a, Message> {
        if let Some(id) = control.id() {
            if self.hidden_controls.contains(id) {
                return Space::new().width(0).height(0).into();
            }
        }
        let is_disabled = parent_disabled
            || control
                .id()
                .is_some_and(|id| self.disabled_controls.contains(id));
        let panel_id = self.panel_id.map(str::to_string);
        const LABEL_WIDTH: f32 = 110.0;
        match control {
            DialogControl::Date {
                id, label, format, ..
            } => {
                let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let input = text_input(self.hint(id), current)
                    .padding([3, 6])
                    .size(12)
                    .style(marked_input(dimmable_field_style, self.marks.is_invalid(id)))
                    .width(Fill)
                    .on_input_maybe((!is_disabled).then(|| text_change(&panel_id, id)))
                    .on_submit_maybe(self.submit(id, is_disabled));
                row![
                    container(text(label).size(11)).width(Length::Fixed(LABEL_WIDTH)),
                    self.date_field(id, format, input, is_disabled)
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .width(Fill)
                .into()
            }
            DialogControl::Text { id, label, .. } | DialogControl::Number { id, label, .. } => {
                let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let mut input = text_input(self.hint(id), current)
                    .padding([3, 6])
                    .size(12)
                    .style(marked_input(dimmable_field_style, self.marks.is_invalid(id)))
                    .on_submit_maybe(self.submit(id, is_disabled));
                let on_input = (!is_disabled).then(|| text_change(&panel_id, id));
                input = input.on_input_maybe(on_input.clone());
                let steps = self.steps.get(id).map_or(&[][..], Vec::as_slice);
                let input = kit::stepped(input, current, steps, on_input.clone());
                let input = kit::undoing(input, current, on_input);

                row![
                    container(text(label).size(11)).width(Length::Fixed(LABEL_WIDTH)),
                    input
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .width(Fill)
                .into()
            }
            DialogControl::Password { id, label, .. } => {
                let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let mut input = text_input(self.hint(id), current)
                    .secure(true)
                    .padding([3, 6])
                    .size(12)
                    .style(marked_input(dimmable_field_style, self.marks.is_invalid(id)))
                    .width(Fill)
                    .on_submit_maybe(self.submit(id, is_disabled));
                let on_input = (!is_disabled).then(|| text_change(&panel_id, id));
                input = input.on_input_maybe(on_input.clone());
                let input = kit::undoing(input, current, on_input);
                row![
                    container(text(label).size(11)).width(Length::Fixed(LABEL_WIDTH)),
                    input
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .width(Fill)
                .into()
            }
            DialogControl::Slider {
                id,
                label,
                default,
                min,
                max,
                step,
            } => {
                let (lo, hi) = if min.is_finite() && max.is_finite() {
                    (min.min(*max), min.max(*max))
                } else {
                    (0.0, 100.0)
                };
                let fallback = if default.is_finite() { *default } else { lo };
                let val = self
                    .text_values
                    .get(id)
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|n| n.is_finite())
                    .unwrap_or(fallback)
                    .clamp(lo, hi);
                let id_clone = id.clone();
                let pid = panel_id.clone();
                let mut sl = slider(lo..=hi, val, move |v| {
                    if is_disabled {
                        Message::Noop
                    } else if let Some(p) = pid.clone() {
                        Message::PluginPanel(PluginPanelMsg::SliderChange(p, id_clone.clone(), v))
                    } else {
                        Message::PluginDialog(PluginDialogMsg::SliderChange(id_clone.clone(), v))
                    }
                })
                .width(Fill);
                if let Some(st) = step.filter(|s| s.is_finite() && *s > 0.0) {
                    sl = sl.step(st);
                }
                row![
                    container(text(label).size(11)).width(Length::Fixed(LABEL_WIDTH)),
                    sl,
                    text(format_slider_value(val)).size(11)
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .width(Fill)
                .into()
            }
            DialogControl::Checkbox { id, label, .. } => {
                let current = self.bool_values.get(id).copied().unwrap_or(false);
                let id_clone = id.clone();
                let pid = panel_id.clone();
                let mut cb = checkbox(current).label(label).size(14).text_size(12);
                if !is_disabled {
                    cb = cb.on_toggle(move |checked| {
                        if let Some(p) = pid.clone() {
                            Message::PluginPanel(PluginPanelMsg::BoolToggle(p, id_clone.clone(), checked))
                        } else {
                            Message::PluginDialog(PluginDialogMsg::BoolToggle(id_clone.clone(), checked))
                        }
                    });
                }

                row![Space::new().width(Length::Fixed(LABEL_WIDTH)), cb]
                    .spacing(8)
                    .align_y(iced::Alignment::Center)
                    .width(Fill)
                    .into()
            }
            DialogControl::Choice {
                id, label, options, ..
            } => {
                if let Some(search) = self.search_choice(id, label, is_disabled) {
                    return search;
                }
                let current_idx = self.choice_values.get(id).copied().unwrap_or(0);
                let effective_options = self.dynamic_choice_options.get(id).unwrap_or(options);
                let choice_opts: Vec<ChoiceOption> = effective_options
                    .iter()
                    .enumerate()
                    .map(|(i, opt)| ChoiceOption {
                        index: i,
                        label: opt.clone(),
                    })
                    .collect();
                let selected = choice_opts.get(current_idx).cloned();
                let id_clone = id.clone();
                let pid = panel_id.clone();

                let mut picker = pick_list(selected, choice_opts, |opt| opt.label.clone())
                    .padding([3, 6])
                    .text_size(12)
                    .style(marked_pick_list(iced::widget::pick_list::default, self.marks.is_invalid(id)))
                    .width(Fill);
                if !is_disabled {
                    picker = picker.on_select(move |opt| {
                        if let Some(p) = pid.clone() {
                            Message::PluginPanel(PluginPanelMsg::ChoiceSelect(
                                p,
                                id_clone.clone(),
                                opt.index,
                                opt.label.clone(),
                            ))
                        } else {
                            Message::PluginDialog(PluginDialogMsg::ChoiceSelect(id_clone.clone(), opt.index))
                        }
                    });
                }

                row![
                    container(text(label).size(11)).width(Length::Fixed(LABEL_WIDTH)),
                    picker
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .width(Fill)
                .into()
            }
            DialogControl::Color { id, label, .. } => {
                let rgb = self.color_values.get(id).copied().unwrap_or([255, 0, 0]);
                let color_preview =
                    container(Space::new().width(24).height(16)).style(move |theme: &Theme| {
                        container::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgb8(
                                rgb[0], rgb[1], rgb[2],
                            ))),
                            border: iced::Border {
                                color: theme.palette().background.neutral.color,
                                width: 1.0,
                                radius: 2.0.into(),
                            },
                            ..Default::default()
                        }
                    });

                row![
                    container(text(label).size(11)).width(Length::Fixed(LABEL_WIDTH)),
                    row![
                        color_preview,
                        text(format!("RGB({}, {}, {})", rgb[0], rgb[1], rgb[2])).size(11)
                    ]
                    .spacing(6)
                    .align_y(iced::Alignment::Center)
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .width(Fill)
                .into()
            }
            DialogControl::FilePicker { id, label, .. }
            | DialogControl::FolderPicker { id, label, .. } => {
                let current = self.file_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let id_for_pick = id.clone();
                let pid_pick = panel_id.clone();

                let mut input = text_input(self.hint(id), current)
                    .padding([3, 6])
                    .size(12)
                    .style(marked_input(dimmable_field_style, self.marks.is_invalid(id)))
                    .on_submit_maybe(self.submit(id, is_disabled));
                let on_input = (!is_disabled).then(|| file_text_change(&panel_id, id));
                input = input.on_input_maybe(on_input.clone());
                let input = kit::undoing(input, current, on_input);

                let mut browse_btn = button(text(crate::tr!("plugin-dialog", "browse")).size(11))
                    .style(button_style(false))
                    .padding([3, 6]);
                if !is_disabled {
                    let msg = if let Some(p) = pid_pick {
                        Message::PluginPanel(PluginPanelMsg::FilePick(p, id_for_pick))
                    } else {
                        Message::PluginDialog(PluginDialogMsg::FilePick(id_for_pick))
                    };
                    browse_btn = browse_btn.on_press(msg);
                }

                row![
                    container(text(label).size(11)).width(Length::Fixed(LABEL_WIDTH)),
                    row![input, browse_btn]
                        .spacing(4)
                        .align_y(iced::Alignment::Center)
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .width(Fill)
                .into()
            }
            _ => self.view_control_bare(control, parent_disabled),
        }
    }

    pub(super) fn view_control_bare(
        &self,
        control: &'a DialogControl,
        parent_disabled: bool,
    ) -> Element<'a, Message> {
        if let Some(id) = control.id() {
            if self.hidden_controls.contains(id) {
                return Space::new().width(0).height(0).into();
            }
        }
        let is_disabled = parent_disabled
            || control
                .id()
                .is_some_and(|id| self.disabled_controls.contains(id));
        let panel_id = self.panel_id.map(str::to_string);
        match control {
            DialogControl::Tabs {
                id,
                labels,
                pages,
                default_index,
            } => self.tabs(id, labels, pages, *default_index, is_disabled),
            DialogControl::ListRow { id, .. } => list_row(
                self.panel_id,
                control,
                self.bool_values.get(id).copied().unwrap_or(false),
                self.tooltips.contains_key(id),
                is_disabled,
            ),
            DialogControl::Popup {
                id,
                controls,
                width,
            } => self.popup(id, controls, *width, is_disabled),
            DialogControl::HostPicker {
                id,
                label,
                table,
                default,
            } => self.host_picker(id, label, *table, default, is_disabled),
            DialogControl::CadColorPicker { id, label, default } => {
                self.cad_color_picker(id, label, *default, is_disabled)
            }
            DialogControl::TextArea {
                id, label, lines, ..
            } => self.text_area(id, label, *lines, is_disabled),
            DialogControl::Sketch {
                id,
                width,
                height,
                items,
            } => {
                let picture = sketch_view(self.sketches.get(id).unwrap_or(items), *width, *height);
                preview(
                    self.panel_id,
                    id,
                    self.pointer_use(id, is_disabled),
                    picture,
                    Units::Marks(*width),
                )
            }
            DialogControl::Map { .. } => match self.maps {
                Some(maps) => map::map_view(control, maps),
                None => map::only_in_a_dialog(),
            },
            DialogControl::InfoText { text: msg, align_h }
            | DialogControl::Label {
                text: msg, align_h, ..
            } => {
                let display_msg = control
                    .id()
                    .and_then(|id| self.text_values.get(id))
                    .map_or(msg.as_str(), String::as_str);
                let mut t = text(display_msg)
                    .size(12)
                    .style(|theme: &Theme| text::Style {
                        color: Some(crate::ui::style::readable::muted_text(theme)),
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
            DialogControl::StyledText {
                text: msg,
                style,
                align_h,
            } => {
                let size = if *style == TextStyle::Heading { 15 } else { 12 };
                styled_text(text(msg).size(size), *style, *align_h)
            }
            DialogControl::Svg { id, height, .. } => {
                let image = self.svg_handles.get(id);
                let picture = svg_image(image, *height);
                let Some(image) = image else { return picture };
                let on = self.pointer_use(id, is_disabled);
                preview(self.panel_id, id, on, picture, Units::Parts(image.clone()))
            }
            DialogControl::Row {
                controls,
                align_h,
                align_v,
            } => {
                let mut row_el = row![].spacing(8);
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
            DialogControl::Sized { controls, width } => {
                stacked(controls, self.hidden_controls, 8.0, |c| self.view_control_inner(c, is_disabled))
                    .width(sized_width(*width))
                    .into()
            }
            DialogControl::Scroll { controls, max_height } => scrolled(
                stacked(controls, self.hidden_controls, 8.0, |c| self.view_control_inner(c, is_disabled)),
                *max_height,
            ),
            DialogControl::Column {
                controls,
                align_h,
                align_v,
            } => {
                let mut col_el = stacked(controls, self.hidden_controls, 8.0, |c| {
                    self.view_control_inner(c, is_disabled)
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
            DialogControl::Button {
                id,
                label,
                action,
                align_h,
                width,
            }
            | DialogControl::StyledButton {
                id,
                label,
                action,
                align_h,
                width,
                ..
            } => {
                // A styled button (API v36) in the primary style is drawn as
                // the dialog's confirm button is.
                let primary = matches!(
                    control,
                    DialogControl::StyledButton {
                        style: ButtonStyle::Primary,
                        ..
                    }
                );
                let cid = id.clone();
                let act = action.clone();
                let pid = panel_id.clone();
                let mut label_txt = text(label).size(12);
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
                } else if self.panel_id.is_some() {
                    label_txt = label_txt.align_x(iced::alignment::Horizontal::Center);
                }
                if self.panel_id.is_some() && width.is_none() {
                    label_txt = label_txt.width(Fill);
                }
                let mut btn = button(label_txt)
                    .style(button_style(primary))
                    .padding([5, 10]);
                if !is_disabled {
                    let msg = if let Some(p) = pid {
                        Message::PluginPanel(PluginPanelMsg::ButtonClick(p, cid, act))
                    } else {
                        Message::PluginDialog(PluginDialogMsg::ButtonClick(cid, act))
                    };
                    btn = btn.on_press(msg);
                }
                if let Some(w) = width {
                    btn = btn.width(Length::Fixed(*w));
                } else if self.panel_id.is_some() {
                    btn = btn.width(Fill);
                }
                btn.into()
            }
            DialogControl::Date {
                id, label, format, ..
            } => {
                let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let input = text_input(self.hint(id), current)
                    .padding(5)
                    .size(12)
                    .style(marked_input(dimmable_field_style, self.marks.is_invalid(id)))
                    .width(Fill)
                    .on_input_maybe((!is_disabled).then(|| text_change(&panel_id, id)))
                    .on_submit_maybe(self.submit(id, is_disabled));
                column![
                    text(label).size(11),
                    self.date_field(id, format, input, is_disabled)
                ]
                .spacing(4)
                .width(Fill)
                .into()
            }
            DialogControl::Text { id, label, .. } | DialogControl::Number { id, label, .. } => {
                let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let mut input = text_input(self.hint(id), current)
                    .padding(5)
                    .size(12)
                    .style(marked_input(dimmable_field_style, self.marks.is_invalid(id)))
                    .on_submit_maybe(self.submit(id, is_disabled));
                let on_input = (!is_disabled).then(|| text_change(&panel_id, id));
                input = input.on_input_maybe(on_input.clone());
                let steps = self.steps.get(id).map_or(&[][..], Vec::as_slice);
                let input = kit::stepped(input, current, steps, on_input.clone());
                let input = kit::undoing(input, current, on_input);

                column![text(label).size(11), input]
                    .spacing(4)
                    .width(Fill)
                    .into()
            }
            DialogControl::Password { id, label, .. } => {
                let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let mut input = text_input(self.hint(id), current)
                    .secure(true)
                    .padding(5)
                    .size(12)
                    .style(marked_input(dimmable_field_style, self.marks.is_invalid(id)))
                    .on_submit_maybe(self.submit(id, is_disabled));
                let on_input = (!is_disabled).then(|| text_change(&panel_id, id));
                input = input.on_input_maybe(on_input.clone());
                let input = kit::undoing(input, current, on_input);
                column![text(label).size(11), input]
                    .spacing(4)
                    .width(Fill)
                    .into()
            }
            DialogControl::Slider {
                id,
                label,
                default,
                min,
                max,
                step,
            } => {
                let (lo, hi) = if min.is_finite() && max.is_finite() {
                    (min.min(*max), min.max(*max))
                } else {
                    (0.0, 100.0)
                };
                let fallback = if default.is_finite() { *default } else { lo };
                let val = self
                    .text_values
                    .get(id)
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|n| n.is_finite())
                    .unwrap_or(fallback)
                    .clamp(lo, hi);
                let id_clone = id.clone();
                let pid = panel_id.clone();
                let mut sl = slider(lo..=hi, val, move |v| {
                    if is_disabled {
                        Message::Noop
                    } else if let Some(p) = pid.clone() {
                        Message::PluginPanel(PluginPanelMsg::SliderChange(p, id_clone.clone(), v))
                    } else {
                        Message::PluginDialog(PluginDialogMsg::SliderChange(id_clone.clone(), v))
                    }
                })
                .width(Fill);
                if let Some(st) = step.filter(|s| s.is_finite() && *s > 0.0) {
                    sl = sl.step(st);
                }
                column![
                    row![
                        text(label).size(11),
                        Space::new().width(Fill),
                        text(format_slider_value(val)).size(11)
                    ]
                    .align_y(iced::Alignment::Center),
                    sl
                ]
                .spacing(4)
                .width(Fill)
                .into()
            }
            DialogControl::RadioGroup {
                id,
                label,
                options,
                horizontal,
                ..
            } => {
                let current_idx = self.choice_values.get(id).copied().unwrap_or(0);
                let effective_options = self.dynamic_choice_options.get(id).unwrap_or(options);
                let make_radio = |idx: usize, opt: &'a String| {
                    let cid = id.clone();
                    let pid = panel_id.clone();
                    let opt_label = opt.clone();
                    form_radio(opt.as_str(), idx, Some(current_idx), move |selected_idx| {
                        if is_disabled {
                            Message::Noop
                        } else if let Some(p) = pid.clone() {
                            Message::PluginPanel(PluginPanelMsg::ChoiceSelect(
                                p,
                                cid.clone(),
                                selected_idx,
                                opt_label.clone(),
                            ))
                        } else {
                            Message::PluginDialog(PluginDialogMsg::ChoiceSelect(
                                cid.clone(),
                                selected_idx,
                            ))
                        }
                    })
                };
                let group: Element<'a, Message> = if *horizontal {
                    let mut r = row![].spacing(12).align_y(iced::Alignment::Center);
                    for (idx, opt) in effective_options.iter().enumerate() {
                        r = r.push(make_radio(idx, opt));
                    }
                    r.into()
                } else {
                    let mut c = column![].spacing(4);
                    for (idx, opt) in effective_options.iter().enumerate() {
                        c = c.push(make_radio(idx, opt));
                    }
                    c.into()
                };
                if label.is_empty() {
                    group
                } else {
                    column![text(label).size(11), group]
                        .spacing(4)
                        .width(Fill)
                        .into()
                }
            }
            DialogControl::ListBox {
                id,
                label,
                options,
                multi_select,
                height,
                ..
            } => {
                let effective_options = self.dynamic_choice_options.get(id).unwrap_or(options);
                let single_idx = self.choice_values.get(id).copied();
                let multi_sel = self.multi_choice_values.get(id);
                let mut list_col = column![].spacing(2).width(Fill);
                let owner = self.panel_id.unwrap_or("");
                let by_row = self.marks.tips_by_row(id);
                for (idx, opt) in effective_options.iter().enumerate() {
                    let is_selected = if *multi_select {
                        multi_sel.is_some_and(|v| v.contains(&idx))
                    } else {
                        single_idx == Some(idx)
                    };
                    let cid = id.clone();
                    let pid = panel_id.clone();
                    let row_id = ocs_plugin_api::dialog::list_row_id(id, idx);
                    if let Some(node) = self.list_trees.get(id).and_then(|rows| rows.get(idx)) {
                        let message = |kind: fn(String, String, usize) -> PluginPanelMsg,
                                       own: fn(String, usize) -> PluginDialogMsg| {
                            match &pid {
                                Some(p) => Message::PluginPanel(kind(p.clone(), cid.clone(), idx)),
                                None => Message::PluginDialog(own(cid.clone(), idx)),
                            }
                        };
                        let enabled = !is_disabled && !self.disabled_controls.contains(&row_id);
                        list_col = list_col.push(self.marks.row(owner, id, idx, by_row, list_tree_row(
                            opt,
                            *node,
                            self.row_colors.get(&row_id),
                            self.marks.is_italic(&row_id),
                            is_selected,
                            enabled.then(|| {
                                (
                                    message(PluginPanelMsg::ListSelect, PluginDialogMsg::ListSelect),
                                    message(PluginPanelMsg::ListRightClick, PluginDialogMsg::ListRightClick),
                                )
                            }),
                            (!is_disabled)
                                .then(|| message(PluginPanelMsg::ListToggle, PluginDialogMsg::ListToggle)),
                        )));
                        continue;
                    }
                    let content = list_row_content(
                        text(opt.as_str()).size(12).font(row_font(self.marks.is_italic(&row_id))),
                        self.row_colors.get(&row_id),
                    );
                    let mut item_btn = button(content)
                        .width(Fill)
                        .padding([4, 8])
                        .style(move |theme: &Theme, status| {
                            let palette = theme.palette();
                            let bg = if is_selected {
                                palette.primary.weak.color
                            } else if matches!(status, button::Status::Hovered) {
                                palette.background.strong.color
                            } else {
                                iced::Color::TRANSPARENT
                            };
                            button::Style {
                                background: Some(iced::Background::Color(bg)),
                                text_color: if matches!(status, button::Status::Disabled) {
                                    palette.background.base.text.scale_alpha(0.5)
                                } else {
                                    palette.background.base.text
                                },
                                border: iced::Border {
                                    radius: 2.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }
                        });
                    let row_disabled = self.disabled_controls.contains(&row_id);
                    if is_disabled || row_disabled {
                        list_col = list_col.push(self.marks.row(owner, id, idx, by_row, item_btn));
                        continue;
                    }
                    let (left, right) = if let Some(p) = pid {
                        (
                            Message::PluginPanel(PluginPanelMsg::ListSelect(p.clone(), cid.clone(), idx)),
                            Message::PluginPanel(PluginPanelMsg::ListRightClick(p, cid, idx)),
                        )
                    } else {
                        (
                            Message::PluginDialog(PluginDialogMsg::ListSelect(cid.clone(), idx)),
                            Message::PluginDialog(PluginDialogMsg::ListRightClick(cid, idx)),
                        )
                    };
                    item_btn = item_btn.on_press(left);
                    list_col =
                        list_col.push(self.marks.row(owner, id, idx, by_row, iced::widget::mouse_area(item_btn).on_right_press(right)));
                }
                let box_h = height
                    .filter(|h| h.is_finite())
                    .unwrap_or(120.0)
                    .clamp(48.0, 360.0);
                let fills = self.panel_def.is_some_and(|def| def.fill_height(id).is_some());
                let (box_h, outer_h) = if fills { (Fill, Fill) } else { (Length::Fixed(box_h), Length::Shrink) };
                let list_box = container(Marks::list(owner, id, list_col).height(box_h))
                    .padding(4)
                    .width(Fill)
                    .height(outer_h)
                    .style(|theme: &Theme| {
                        let palette = theme.palette();
                        container::Style {
                            background: Some(iced::Background::Color(
                                palette.background.weak.color,
                            )),
                            border: iced::Border {
                                color: palette.background.neutral.color,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        }
                    });
                if label.is_empty() {
                    list_box.into()
                } else {
                    column![self.marks.tipped(by_row, id, id, text(label).size(11)), list_box]
                        .spacing(4)
                        .width(Fill)
                        .height(outer_h)
                        .into()
                }
            }
            DialogControl::ImageButton {
                id,
                label,
                height,
                action,
                ..
            } => {
                let cid = id.clone();
                let pid = panel_id.clone();
                let act = action.clone();
                let img = svg_image(self.svg_handles.get(id), Some(height.unwrap_or(32.0)));
                let content: Element<'a, Message> = if let Some(lbl) = label.as_deref().filter(|s| !s.is_empty()) {
                    column![img, text(lbl).size(11)]
                        .spacing(4)
                        .align_x(iced::Alignment::Center)
                        .into()
                } else {
                    img
                };
                let mut btn = button(content)
                    .style(button_style(false))
                    .padding([6, 10]);
                if !is_disabled {
                    let msg = if let Some(p) = pid {
                        Message::PluginPanel(PluginPanelMsg::ButtonClick(p, cid, act))
                    } else {
                        Message::PluginDialog(PluginDialogMsg::ButtonClick(cid, act))
                    };
                    btn = btn.on_press(msg);
                }
                btn.into()
            }
            DialogControl::Checkbox { id, label, .. } => {
                let current = self.bool_values.get(id).copied().unwrap_or(false);
                let id_clone = id.clone();
                let pid = panel_id.clone();
                let mut cb = checkbox(current).label(label).size(14).text_size(12);
                if !is_disabled {
                    cb = cb.on_toggle(move |checked| {
                        if let Some(p) = pid.clone() {
                            Message::PluginPanel(PluginPanelMsg::BoolToggle(p, id_clone.clone(), checked))
                        } else {
                            Message::PluginDialog(PluginDialogMsg::BoolToggle(id_clone.clone(), checked))
                        }
                    });
                }
                cb.into()
            }
            DialogControl::Choice {
                id, label, options, ..
            } => {
                if let Some(search) = self.search_choice(id, label, is_disabled) {
                    return search;
                }
                let current_idx = self.choice_values.get(id).copied().unwrap_or(0);
                let effective_options = self.dynamic_choice_options.get(id).unwrap_or(options);
                let choice_opts: Vec<ChoiceOption> = effective_options
                    .iter()
                    .enumerate()
                    .map(|(i, opt)| ChoiceOption {
                        index: i,
                        label: opt.clone(),
                    })
                    .collect();
                let selected = choice_opts.get(current_idx).cloned();
                let id_clone = id.clone();
                let pid = panel_id.clone();

                let mut picker = pick_list(selected, choice_opts, |opt| opt.label.clone())
                    .padding([3, 6])
                    .text_size(12)
                    .style(marked_pick_list(iced::widget::pick_list::default, self.marks.is_invalid(id)));
                if !is_disabled {
                    picker = picker.on_select(move |opt| {
                        if let Some(p) = pid.clone() {
                            Message::PluginPanel(PluginPanelMsg::ChoiceSelect(
                                p,
                                id_clone.clone(),
                                opt.index,
                                opt.label.clone(),
                            ))
                        } else {
                            Message::PluginDialog(PluginDialogMsg::ChoiceSelect(id_clone.clone(), opt.index))
                        }
                    });
                }

                column![text(label).size(11), picker]
                    .spacing(4)
                    .width(Fill)
                    .into()
            }
            DialogControl::Color { id, label, .. } => {
                let rgb = self.color_values.get(id).copied().unwrap_or([255, 0, 0]);
                let color_preview =
                    container(Space::new().width(24).height(18)).style(move |theme: &Theme| {
                        container::Style {
                            background: Some(iced::Background::Color(iced::Color::from_rgb8(
                                rgb[0], rgb[1], rgb[2],
                            ))),
                            border: iced::Border {
                                color: theme.palette().background.neutral.color,
                                width: 1.0,
                                radius: 2.0.into(),
                            },
                            ..Default::default()
                        }
                    });

                column![
                    text(label).size(11),
                    row![
                        color_preview,
                        text(format!("RGB({}, {}, {})", rgb[0], rgb[1], rgb[2])).size(11)
                    ]
                    .spacing(8)
                    .align_y(iced::Alignment::Center)
                ]
                .spacing(4)
                .into()
            }
            DialogControl::FilePicker { id, label, .. }
            | DialogControl::FolderPicker { id, label, .. } => {
                let current = self.file_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let id_for_pick = id.clone();
                let pid_pick = panel_id.clone();

                let mut input = text_input(self.hint(id), current)
                    .padding(5)
                    .size(12)
                    .style(marked_input(dimmable_field_style, self.marks.is_invalid(id)))
                    .on_submit_maybe(self.submit(id, is_disabled));
                let on_input = (!is_disabled).then(|| file_text_change(&panel_id, id));
                input = input.on_input_maybe(on_input.clone());
                let input = kit::undoing(input, current, on_input);

                let mut browse_btn = button(text(crate::tr!("plugin-dialog", "browse")).size(11))
                    .style(button_style(false))
                    .padding([4, 8]);
                if !is_disabled {
                    let msg = if let Some(p) = pid_pick {
                        Message::PluginPanel(PluginPanelMsg::FilePick(p, id_for_pick))
                    } else {
                        Message::PluginDialog(PluginDialogMsg::FilePick(id_for_pick))
                    };
                    browse_btn = browse_btn.on_press(msg);
                }

                column![
                    text(label).size(11),
                    row![input, browse_btn]
                        .spacing(6)
                        .align_y(iced::Alignment::Center)
                ]
                .spacing(4)
                .width(Fill)
                .into()
            }
            DialogControl::Fields {
                id,
                title,
                controls,
                ..
            } => {
                let mut group_col = column![].spacing(6).width(Fill);
                let is_collapsed = self.collapsed_sections.contains(id);

                if let Some(t) = title {
                    let id_for_toggle = id.clone();
                    let pid = panel_id.clone();

                    let toggle_msg = if let Some(p) = pid {
                        Message::PluginPanel(PluginPanelMsg::SectionToggle(p, id_for_toggle))
                    } else {
                        Message::PluginDialog(PluginDialogMsg::SectionToggle(id_for_toggle))
                    };
                    let header_btn = button(
                        row![
                            if is_collapsed {
                                crate::ui::icons::themed_arrow_right(10.0)
                            } else {
                                crate::ui::icons::themed_arrow_down(10.0)
                            },
                            text(t).size(12),
                        ]
                        .spacing(6)
                        .align_y(iced::Alignment::Center),
                    )
                    .on_press(toggle_msg)
                    .style(button::text)
                    .padding([2, 4]);

                    group_col = group_col.push(header_btn);
                    if !is_collapsed {
                        group_col = group_col.push(rule::horizontal(1));
                    }
                }

                if !is_collapsed {
                    let inner_items = stacked(controls, self.hidden_controls, 6.0, |c| {
                        self.view_field_item(c, is_disabled)
                    });
                    group_col = group_col.push(inner_items.width(Fill));
                }

                container(group_col)
                    .padding([8, 10])
                    .style(|theme: &Theme| {
                        let palette = theme.palette();
                        container::Style {
                            background: Some(iced::Background::Color(
                                palette.background.weak.color,
                            )),
                            border: iced::Border {
                                color: palette.background.neutral.color,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        }
                    })
                    .width(Fill)
                    .into()
            }
            DialogControl::Table {
                id,
                label,
                headers,
                allow_add,
                allow_delete,
                ..
            }
            | DialogControl::TypedTable {
                id,
                label,
                headers,
                allow_add,
                allow_delete,
                ..
            } => {
                let kinds = control.table_column_kinds();
                let (sort, widths, on_sort) = self.table_columns(id);
                let mut table_col = column![].spacing(6).width(Fill);

                if let Some(lbl) = label {
                    table_col = table_col.push(text(lbl).size(12));
                }

                let mut grid_col = column![].spacing(0).width(Fill);

                // Table headers
                let mut header_row = row![]
                    .spacing(0)
                    .align_y(iced::Alignment::Center)
                    .width(Fill);
                for (c_idx, h) in headers.iter().enumerate() {
                    let title = header_title(text(h).size(11).into(), sort, c_idx);
                    let header = container(title)
                        .padding([5, 8])
                        .width(column_width(widths, c_idx))
                        .style(|theme: &Theme| container::Style {
                            border: iced::Border {
                                color: theme.palette().background.neutral.color.scale_alpha(0.3),
                                width: 1.0,
                                radius: 0.0.into(),
                            },
                            ..Default::default()
                        });
                    header_row = header_row.push(crate::ui::kit::tooltip(
                        sortable(header.into(), on_sort(c_idx)),
                        h.as_str(),
                        crate::ui::kit::TipPosition::Bottom,
                    ));
                }
                if *allow_delete {
                    header_row = header_row.push(Space::new().width(Length::Fixed(28.0)));
                }
                grid_col = grid_col.push(
                    container(header_row)
                        .style(|theme: &Theme| {
                            let palette = theme.palette();
                            container::Style {
                                background: Some(iced::Background::Color(
                                    palette.background.weakest.color,
                                )),
                                border: iced::Border {
                                    color: palette.background.neutral.color,
                                    width: 1.0,
                                    radius: 0.0.into(),
                                },
                                ..Default::default()
                            }
                        })
                        .width(Fill),
                );

                // Table data rows
                let current_rows = self.table_values.get(id);
                let mut rows_list = column![].spacing(0).width(Fill);

                if let Some(rows) = current_rows {
                    for (shown, r_idx) in display_order(rows, sort).into_iter().enumerate() {
                        let row_cells = &rows[r_idx];
                        let mut r_widget = row![]
                            .spacing(0)
                            .align_y(iced::Alignment::Center)
                            .width(Fill);
                        for (c_idx, cell_text) in row_cells.iter().enumerate() {
                            let mut ti = text_input("", cell_text.as_str())
                                .style(|theme: &Theme, status| {
                                    let palette = theme.palette();
                                    match status {
                                        text_input::Status::Focused { .. } => text_input::Style {
                                            background: iced::Background::Color(
                                                palette.background.base.color,
                                            ),
                                            border: iced::Border {
                                                color: palette.primary.base.color,
                                                width: 1.0,
                                                radius: 2.0.into(),
                                            },
                                            icon: palette.background.base.text,
                                            placeholder: crate::ui::style::readable::hint_text(
                                                theme,
                                            ),
                                            value: palette.background.base.text,
                                            selection: palette.primary.base.color.scale_alpha(0.5),
                                        },
                                        text_input::Status::Hovered => text_input::Style {
                                            background: iced::Background::Color(
                                                palette.background.weak.color,
                                            ),
                                            border: iced::Border {
                                                color: palette.background.neutral.color,
                                                width: 1.0,
                                                radius: 2.0.into(),
                                            },
                                            icon: palette.background.base.text,
                                            placeholder: crate::ui::style::readable::hint_text(
                                                theme,
                                            ),
                                            value: palette.background.base.text,
                                            selection: palette.primary.base.color.scale_alpha(0.5),
                                        },
                                        _ => text_input::Style {
                                            background: iced::Background::Color(
                                                iced::Color::TRANSPARENT,
                                            ),
                                            border: iced::Border {
                                                color: iced::Color::TRANSPARENT,
                                                width: 1.0,
                                                radius: 0.0.into(),
                                            },
                                            icon: palette.background.base.text,
                                            placeholder: crate::ui::style::readable::hint_text(
                                                theme,
                                            ),
                                            value: palette.background.base.text,
                                            selection: palette.primary.base.color.scale_alpha(0.5),
                                        },
                                    }
                                })
                                .padding([4, 6])
                                .size(12)
                                .width(Fill)
                                .on_submit_maybe(panel_keeps_enter(&panel_id, is_disabled));
                            let on_input =
                                (!is_disabled).then(|| table_cell_change(&panel_id, id, r_idx, c_idx));
                            ti = ti.on_input_maybe(on_input.clone());

                            let cell = typed_table_cell(
                                kinds.get(c_idx),
                                cell_text,
                                kit::undoing(ti, cell_text, on_input),
                                is_disabled,
                                12.0,
                                table_cell_change(&panel_id, id, r_idx, c_idx),
                                table_fill_column(&panel_id, id, r_idx, c_idx),
                            );
                            let cell_container = container(cell)
                                .width(column_width(widths, c_idx))
                                .style(|theme: &Theme| container::Style {
                                    border: iced::Border {
                                        color: theme
                                            .palette()
                                            .background
                                            .neutral
                                            .color
                                            .scale_alpha(0.2),
                                        width: 1.0,
                                        radius: 0.0.into(),
                                    },
                                    ..Default::default()
                                });
                            r_widget = r_widget.push(cell_container);
                        }
                        if *allow_delete {
                            let id_del = id.clone();
                            let pid_del = panel_id.clone();
                            let mut del_btn = button(crate::ui::icons::themed_secondary(
                                crate::ui::icons::CLOSE,
                                10.0,
                            ))
                            .style(button::text)
                            .padding([3, 8]);
                            if !is_disabled {
                                let msg = if let Some(p) = pid_del {
                                    Message::PluginPanel(PluginPanelMsg::TableRemoveRow(p, id_del, r_idx))
                                } else {
                                    Message::PluginDialog(PluginDialogMsg::TableRemoveRow(id_del, r_idx))
                                };
                                del_btn = del_btn.on_press(msg);
                            }
                            r_widget = r_widget.push(del_btn);
                        }

                        let row_container =
                            container(r_widget).width(Fill).style(move |theme: &Theme| {
                                let palette = theme.palette();
                                let bg = if shown % 2 == 0 {
                                    palette.background.base.color
                                } else {
                                    palette.background.weak.color
                                };
                                container::Style {
                                    background: Some(iced::Background::Color(bg)),
                                    border: iced::Border {
                                        color: palette.background.neutral.color.scale_alpha(0.25),
                                        width: 1.0,
                                        radius: 0.0.into(),
                                    },
                                    ..Default::default()
                                }
                            });

                        rows_list = rows_list.push(
                            mouse_area(row_container)
                                .on_press(table_row_click(&panel_id, id, r_idx)),
                        );
                    }
                }

                // Bounded like the dock panel tables: a full-height table of
                // thousands of rows exhausts memory on every repaint.
                let long_table =
                    self.table_values.get(id).map_or(0, |rows| rows.len()) > TABLE_SHRINK_ROWS;
                let scrollable_rows = scrollable(rows_list)
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::default(),
                    ))
                    .height(if long_table {
                        Length::Fixed(TABLE_MAX_HEIGHT_PX)
                    } else {
                        Length::Shrink
                    })
                    .width(Fill);

                grid_col = grid_col.push(scrollable_rows);

                let grid_container = container(grid_col)
                    .style(|theme: &Theme| {
                        let palette = theme.palette();
                        container::Style {
                            background: Some(iced::Background::Color(
                                palette.background.base.color,
                            )),
                            border: iced::Border {
                                color: palette.background.neutral.color,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        }
                    })
                    .width(Fill);

                table_col = table_col.push(grid_container);

                if *allow_add {
                    let id_add = id.clone();
                    let pid_add = panel_id.clone();
                    let mut add_btn = button(text(crate::t!("Add row").into_owned()).size(11))
                        .style(button_style(false))
                        .padding([4, 10]);
                    if !is_disabled {
                        let msg = if let Some(p) = pid_add {
                            Message::PluginPanel(PluginPanelMsg::TableAddRow(p, id_add))
                        } else {
                            Message::PluginDialog(PluginDialogMsg::TableAddRow(id_add))
                        };
                        add_btn = add_btn.on_press(msg);
                    }
                    table_col = table_col.push(row![Space::new().width(Fill), add_btn].width(Fill));
                }

                container(table_col)
                    .padding([8, 10])
                    .style(|theme: &Theme| {
                        let palette = theme.palette();
                        container::Style {
                            background: Some(iced::Background::Color(
                                palette.background.weak.color,
                            )),
                            border: iced::Border {
                                color: palette.background.neutral.color,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        }
                    })
                    .width(Fill)
                    .into()
            }
            DialogControl::HostPagedTable {
                id,
                label,
                columns,
                key_column,
                tree,
                ..
            } => {
                // The host-served projection exists for a dock panel only;
                // a modal dialog's binding is refused when it opens.
                match self.host_tables {
                    Some(host_tables) => crate::ui::window::plugin_panel::host_paged_table_body(
                        self.panel_id.unwrap_or_default(),
                        id,
                        label.as_ref(),
                        columns,
                        key_column,
                        *tree,
                        host_tables.get(id),
                    ),
                    None => text(
                        "A host-paged table opens in a dock panel, not in a dialog.",
                    )
                    .size(11)
                    .into(),
                }
            }
        }
    }
}

/// A [`DialogControl::StyledText`] (API v19), shared by dialogs and dock
/// panels: `shown`, at the size of the surface it is on, in `style`.
pub fn styled_text<'a>(
    shown: iced::widget::Text<'a>,
    style: TextStyle,
    align_h: Option<HorizontalAlign>,
) -> Element<'a, Message> {
    let shown = in_text_style(shown, style);
    match align_h {
        Some(h) => container(shown.align_x(match h {
            HorizontalAlign::Left => iced::alignment::Horizontal::Left,
            HorizontalAlign::Center => iced::alignment::Horizontal::Center,
            HorizontalAlign::Right => iced::alignment::Horizontal::Right,
        }))
        .width(Fill)
        .into(),
        None => shown.into(),
    }
}

/// `shown` in the weight and colour of `style`, at the size it has. Status
/// styles take the theme's own success/warning/danger colour, adjusted in hue
/// only as far as it needs to read on the panel surface.
pub(crate) fn in_text_style<'a>(shown: iced::widget::Text<'a>, style: TextStyle) -> iced::widget::Text<'a> {
    let bold = iced::Font::DEFAULT.weight(iced::font::Weight::Bold);
    match style {
        TextStyle::Normal => shown,
        TextStyle::Muted => shown.style(|theme: &Theme| text::Style {
            color: Some(crate::ui::style::readable::muted_text(theme)),
        }),
        TextStyle::Strong | TextStyle::Heading => shown.font(bold),
        TextStyle::Success | TextStyle::Warning | TextStyle::Danger => {
            shown.font(bold).style(move |theme: &Theme| {
                let palette = theme.palette();
                let accent = match style {
                    TextStyle::Success => palette.success.base.color,
                    TextStyle::Warning => palette.warning.base.color,
                    _ => palette.danger.base.color,
                };
                text::Style {
                    color: Some(crate::ui::style::readable::icon_accent(accent, theme)),
                }
            })
        }
    }
}

/// A [`DialogControl::Svg`] (API v19): the full width, keeping the aspect
/// ratio, or `height` logical pixels tall when given. Nothing when the handle
/// is missing.
pub fn svg_image<'a>(
    handle: Option<&iced::widget::svg::Handle>,
    height: Option<f32>,
) -> Element<'a, Message> {
    let Some(handle) = handle else {
        return Space::new().width(0).height(0).into();
    };
    let image = iced::widget::svg(handle.clone()).width(Fill);
    match height {
        Some(height) => image.height(Length::Fixed(height)).into(),
        None => image.into(),
    }
}
