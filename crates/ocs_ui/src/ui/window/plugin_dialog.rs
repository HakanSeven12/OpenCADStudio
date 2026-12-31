//! Native modal dialog renderer for declarative plugin dialogs.
//!
//! Renders arbitrary `DialogDef` structures declared by plugins into native iced
//! widget trees with rows, columns, inputs, checkboxes, pick lists, and buttons,
//! matching the OpenCADStudio design system and theme.

pub(crate) use crate::ui::style::linetype::read_scale as plugin_number;
use iced::widget::{Space, column, container, row, scrollable};
use iced::{Element, Fill, Length, Theme};
use ocs_plugin_api::dialog::{
    ButtonStyle, DialogControl, DialogDef, DialogResponse, DialogValue, HorizontalAlign,
    PointerUse, TableColumnKind, TextStyle, VerticalAlign,
};
use std::collections::{HashMap, HashSet};

use crate::ui::message::Message;
use crate::ui::style::form::{button_style, dialog_button, dimmable_field_style, form_radio};
use crate::ui::window::plugin_panel::PluginPanelMsg;

mod controls;
mod form_view;
mod host_pickers;
mod list_row;
mod map;
mod marks;
mod popup;
mod preview_pointer;
mod search_choice;
mod sketch;
mod table_columns;
mod tabs;
mod text_area;
mod tooltips;

pub(crate) use list_row::{grouped, list_row, stacked};
pub(crate) use popup::popup;
pub use popup::popup_ids;
pub(crate) use preview_pointer::{preview, Units};

pub use controls::*;
pub use form_view::*;
pub use map::Maps;
pub use marks::Marks;
pub(crate) use marks::{mark_edge, marked_input, marked_pick_list};
pub(crate) use map::only_in_a_dialog;
pub use host_pickers::{HostPickers, acad_color, cad_color};
pub(crate) use host_pickers::{
    PickerMessages, current_cad_color, host_color_field, host_name_field,
};
pub use search_choice::SearchChoices;
pub(crate) use search_choice::search_field;
pub use sketch::Sketches;
pub(crate) use sketch::sketch_view;
pub use table_columns::{TableSorts, column_width, display_order};
pub(crate) use table_columns::{header_title, sort_message, sortable};
pub use text_area::TextAreas;
pub(crate) use text_area::text_area_field;

/// State backing an active declarative plugin modal dialog.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginDialogState {
    pub def: DialogDef,
    pub tab_id: Option<u64>,
    pub plugin_id: Option<String>,
    pub command_id: Option<u64>,
    /// A running command opened it: the dialog goes when that command does.
    pub of_command: bool,
    pub text_values: HashMap<String, String>,
    pub bool_values: HashMap<String, bool>,
    pub choice_values: HashMap<String, usize>,
    pub multi_choice_values: HashMap<String, Vec<usize>>,
    pub color_values: HashMap<String, [u8; 3]>,
    pub file_values: HashMap<String, String>,
    pub table_values: HashMap<String, Vec<Vec<String>>>,
    pub collapsed_sections: HashSet<String>,
    pub disabled_controls: HashSet<String>,
    /// Current list row accents, independent of selection and enabled state.
    pub row_colors: HashMap<String, [u8; 3]>,
    /// The lists shown as trees, by list id (API v90).
    pub list_trees: HashMap<String, Vec<ocs_plugin_api::dialog::ListTreeRow>>,
    pub hidden_controls: HashSet<String>,
    pub dynamic_choice_options: HashMap<String, Vec<String>>,
    /// The typed filter and list of each searchable dropdown (api v60).
    pub search_choices: SearchChoices,
    /// The drawing's names and the open colour list of the host pickers
    /// (api v61).
    pub host_pickers: HostPickers,
    /// The editor of each text area (api v62).
    pub text_areas: TextAreas,
    /// The display sort of each sorted table (api v63).
    pub table_sorts: TableSorts,
    /// The drawings the plugin sent its sketches since they opened (api
    /// v64).
    pub sketches: Sketches,
    /// What the plugin gave the dialog's maps since they opened (api v95).
    pub maps: Maps,
    /// The fields marked as wrong and the rows brought into view (api v103).
    pub marks: Marks,
    /// Parsed-once handles of the dialog's [`DialogControl::Svg`] images,
    /// by control id (see [`collect_svg_handles`]).
    pub svg_handles: HashMap<String, iced::widget::svg::Handle>,
    /// The date field whose calendar is open, and the month it shows.
    pub open_calendar: crate::ui::window::date_field::OpenCalendar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceOption {
    pub index: usize,
    pub label: String,
}

impl std::fmt::Display for ChoiceOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.label)
    }
}

impl PluginDialogState {
    pub fn title(&self) -> String {
        self.def.title.clone()
    }

    pub fn new(def: DialogDef) -> Self {
        let mut text_values = HashMap::new();
        let mut bool_values = HashMap::new();
        let mut choice_values = HashMap::new();
        let mut multi_choice_values = HashMap::new();
        let mut color_values = HashMap::new();
        let mut file_values = HashMap::new();
        let mut table_values = HashMap::new();
        let mut collapsed_sections = HashSet::new();

        #[allow(clippy::too_many_arguments)]
        fn init_control(
            control: &DialogControl,
            text_values: &mut HashMap<String, String>,
            bool_values: &mut HashMap<String, bool>,
            choice_values: &mut HashMap<String, usize>,
            multi_choice_values: &mut HashMap<String, Vec<usize>>,
            color_values: &mut HashMap<String, [u8; 3]>,
            file_values: &mut HashMap<String, String>,
            table_values: &mut HashMap<String, Vec<Vec<String>>>,
            collapsed_sections: &mut HashSet<String>,
        ) {
            match control {
                DialogControl::InfoText { .. }
                | DialogControl::StyledText { .. }
                | DialogControl::Svg { .. }
                | DialogControl::ImageButton { .. }
                | DialogControl::HostPagedTable { .. }
                | DialogControl::Map { .. }
                | DialogControl::Sketch { .. } => {}
                DialogControl::Label { id, text, .. } => {
                    text_values.insert(id.clone(), text.clone());
                }
                DialogControl::Button { .. } | DialogControl::StyledButton { .. } => {}
                DialogControl::Text { id, default, .. }
                | DialogControl::Password { id, default, .. }
                | DialogControl::Date { id, default, .. } => {
                    text_values.insert(id.clone(), default.clone());
                }
                DialogControl::Number { id, default, .. }
                | DialogControl::Slider { id, default, .. } => {
                    text_values.insert(id.clone(), default.to_string());
                }
                DialogControl::Checkbox { id, default, .. } => {
                    bool_values.insert(id.clone(), *default);
                }
                DialogControl::ListRow { id, mark, .. } => {
                    if let Some(mark) = mark {
                        bool_values.insert(id.clone(), mark.is_on());
                    }
                }
                DialogControl::Choice {
                    id, default_index, ..
                }
                | DialogControl::RadioGroup {
                    id, default_index, ..
                } => {
                    choice_values.insert(id.clone(), *default_index);
                }
                DialogControl::ListBox {
                    id,
                    default_selected,
                    multi_select,
                    ..
                } => {
                    if *multi_select {
                        multi_choice_values.insert(id.clone(), default_selected.clone());
                    } else {
                        let first = default_selected.first().copied().unwrap_or(0);
                        choice_values.insert(id.clone(), first);
                    }
                }
                DialogControl::Color { id, default, .. } => {
                    color_values.insert(id.clone(), *default);
                }
                DialogControl::HostPicker { id, default, .. }
                | DialogControl::TextArea { id, default, .. } => {
                    text_values.insert(id.clone(), default.clone());
                }
                DialogControl::CadColorPicker { id, default, .. } => {
                    text_values.insert(id.clone(), default.to_string());
                }
                DialogControl::FilePicker {
                    id, default_path, ..
                }
                | DialogControl::FolderPicker {
                    id, default_path, ..
                } => {
                    file_values.insert(id.clone(), default_path.clone());
                }
                DialogControl::Table { id, rows, .. } | DialogControl::TypedTable { id, rows, .. } => {
                    table_values.insert(id.clone(), rows.clone());
                }
                // A tab strip's selection reads its `default_index` until a
                // tab is picked, like a choice the user has not touched.
                DialogControl::Row { controls, .. }
                | DialogControl::Column { controls, .. }
                | DialogControl::Sized { controls, .. }
                | DialogControl::Scroll { controls, .. }
                | DialogControl::Tabs {
                    pages: controls, ..
                }
                | DialogControl::Popup { controls, .. } => {
                    for c in controls {
                        init_control(
                            c,
                            text_values,
                            bool_values,
                            choice_values,
                            multi_choice_values,
                            color_values,
                            file_values,
                            table_values,
                            collapsed_sections,
                        );
                    }
                }
                DialogControl::Fields {
                    id,
                    controls,
                    collapsed,
                    ..
                } => {
                    if *collapsed {
                        collapsed_sections.insert(id.clone());
                    }
                    for c in controls {
                        init_control(
                            c,
                            text_values,
                            bool_values,
                            choice_values,
                            multi_choice_values,
                            color_values,
                            file_values,
                            table_values,
                            collapsed_sections,
                        );
                    }
                }
            }
        }

        for row in &def.rows {
            for control in &row.controls {
                init_control(
                    control,
                    &mut text_values,
                    &mut bool_values,
                    &mut choice_values,
                    &mut multi_choice_values,
                    &mut color_values,
                    &mut file_values,
                    &mut table_values,
                    &mut collapsed_sections,
                );
            }
        }

        let mut svg_handles = HashMap::new();
        for row in &def.rows {
            collect_svg_handles(&row.controls, &mut svg_handles);
        }
        let disabled_controls = def.disabled.iter().cloned().collect();
        let hidden_controls = def.hidden.iter().cloned().collect();
        let row_colors = def.row_colors.clone();
        let marks = Marks::new(&def.italic_rows, &def.tooltips);
        let list_trees = def.list_trees.clone();
        let search_choices = SearchChoices::build(
            def.rows.iter().map(|r| r.controls.as_slice()),
            &def.searchable,
            &HashMap::new(),
        );
        let text_areas =
            TextAreas::build(def.rows.iter().map(|r| r.controls.as_slice()), &text_values);

        Self {
            def,
            tab_id: None,
            plugin_id: None,
            command_id: None,
            of_command: false,
            text_values,
            bool_values,
            choice_values,
            multi_choice_values,
            color_values,
            file_values,
            table_values,
            collapsed_sections,
            disabled_controls,
            row_colors,
            list_trees,
            hidden_controls,
            dynamic_choice_options: HashMap::new(),
            search_choices,
            host_pickers: HostPickers::default(),
            text_areas,
            table_sorts: TableSorts::default(),
            sketches: Sketches::default(),
            maps: Maps::default(),
            marks,
            svg_handles,
            open_calendar: None,
        }
    }

    pub fn with_owner(
        mut self,
        tab_id: Option<u64>,
        plugin_id: Option<String>,
        command_id: Option<u64>,
    ) -> Self {
        self.tab_id = tab_id;
        self.plugin_id = plugin_id;
        self.command_id = command_id;
        self
    }

    pub fn reset_values(&mut self) {
        let tab_id = self.tab_id;
        let plugin_id = self.plugin_id.clone();
        let command_id = self.command_id;
        let of_command = self.of_command;
        *self = Self::new(self.def.clone()).with_owner(tab_id, plugin_id, command_id);
        self.of_command = of_command;
    }

    pub fn choice_option_text(&self, control_id: &str, idx: usize) -> String {
        if let Some(opts) = self.dynamic_choice_options.get(control_id) {
            return opts.get(idx).cloned().unwrap_or_default();
        }
        for row in &self.def.rows {
            if let Some(found) = find_choice_option_in_controls(&row.controls, control_id, idx) {
                return found;
            }
        }
        String::new()
    }

    pub fn is_listbox_multi(&self, control_id: &str) -> bool {
        self.def
            .rows
            .iter()
            .any(|r| is_listbox_multi_select(&r.controls, control_id))
    }

    pub fn update_values(&mut self, mut values: HashMap<String, DialogValue>) {
        self.sketches.take_updates(&mut values);
        self.maps.take_updates(&mut values);
        self.marks.take_updates(&mut values);
        apply_control_value_updates(
            values,
            &mut self.text_values,
            &mut self.bool_values,
            &mut self.choice_values,
            &mut self.multi_choice_values,
            &mut self.color_values,
            &mut self.file_values,
            &mut self.table_values,
            &mut self.disabled_controls,
            &mut self.row_colors,
            &mut self.list_trees,
            &mut self.hidden_controls,
            &mut self.dynamic_choice_options,
        );
        self.search_choices.refresh(
            self.def.rows.iter().map(|r| r.controls.as_slice()),
            &self.def.searchable,
            &self.dynamic_choice_options,
        );
        self.text_areas.sync(&self.text_values);
    }

    pub fn collect_response_map(&self) -> HashMap<String, DialogValue> {
        match self.collect_response() {
            DialogResponse::Submitted(map) => map,
            DialogResponse::Cancelled => HashMap::new(),
        }
    }

    fn collect_control_value(&self, control: &DialogControl) -> Option<(String, DialogValue)> {
        match control {
            DialogControl::Label { id, text, .. } => {
                let val = self.text_values.get(id).unwrap_or(text).clone();
                Some((id.clone(), DialogValue::Text(val)))
            }
            DialogControl::InfoText { .. }
            | DialogControl::StyledText { .. }
            | DialogControl::Svg { .. }
            | DialogControl::ImageButton { .. }
            | DialogControl::HostPagedTable { .. }
            | DialogControl::Sketch { .. }
            | DialogControl::Map { .. }
            | DialogControl::Popup { .. }
            | DialogControl::Button { .. }
            | DialogControl::StyledButton { .. }
            | DialogControl::Row { .. }
            | DialogControl::Column { .. }
            | DialogControl::Sized { .. }
            | DialogControl::Scroll { .. } => None,
            DialogControl::Text { id, default, .. }
            | DialogControl::Password { id, default, .. }
            | DialogControl::Date { id, default, .. } => {
                let val = self
                    .text_values
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| default.clone());
                Some((id.clone(), DialogValue::Text(val)))
            }
            DialogControl::Number {
                id,
                default,
                min,
                max,
                ..
            } => {
                let parsed = self
                    .text_values
                    .get(id)
                    .and_then(|s| plugin_number(s))
                    .unwrap_or(*default);
                let clamped = match (*min, *max) {
                    (Some(lo), Some(hi)) => parsed.clamp(lo, hi),
                    (Some(lo), None) => parsed.max(lo),
                    (None, Some(hi)) => parsed.min(hi),
                    (None, None) => parsed,
                };
                Some((id.clone(), DialogValue::Number(clamped)))
            }
            DialogControl::Slider {
                id,
                default,
                min,
                max,
                ..
            } => {
                let (lo, hi) = if min.is_finite() && max.is_finite() {
                    (min.min(*max), min.max(*max))
                } else {
                    (0.0, 100.0)
                };
                let fallback = if default.is_finite() { *default } else { lo };
                let parsed = self
                    .text_values
                    .get(id)
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|n| n.is_finite())
                    .unwrap_or(fallback);
                Some((id.clone(), DialogValue::Number(parsed.clamp(lo, hi))))
            }
            DialogControl::Checkbox { id, default, .. } => {
                let val = self.bool_values.get(id).copied().unwrap_or(*default);
                Some((id.clone(), DialogValue::Bool(val)))
            }
            DialogControl::ListRow { id, mark, .. } => {
                let val = self.bool_values.get(id).copied().unwrap_or(mark.as_ref()?.is_on());
                Some((id.clone(), DialogValue::Bool(val)))
            }
            DialogControl::Choice {
                id,
                options,
                default_index,
                ..
            }
            | DialogControl::RadioGroup {
                id,
                options,
                default_index,
                ..
            }
            | DialogControl::Tabs {
                id,
                labels: options,
                default_index,
                ..
            } => {
                let idx = self
                    .choice_values
                    .get(id)
                    .copied()
                    .unwrap_or(*default_index);
                let effective_options = self.dynamic_choice_options.get(id).unwrap_or(options);
                let text = effective_options.get(idx).cloned().unwrap_or_default();
                Some((id.clone(), DialogValue::Choice { index: idx, text }))
            }
            DialogControl::ListBox {
                id,
                options,
                default_selected,
                multi_select,
                ..
            } => {
                let effective_options = self.dynamic_choice_options.get(id).unwrap_or(options);
                if *multi_select {
                    let indices = self
                        .multi_choice_values
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| default_selected.clone());
                    let texts = indices
                        .iter()
                        .filter_map(|&i| effective_options.get(i).cloned())
                        .collect();
                    Some((id.clone(), DialogValue::MultiChoice { indices, texts }))
                } else {
                    let idx = self
                        .choice_values
                        .get(id)
                        .copied()
                        .unwrap_or_else(|| default_selected.first().copied().unwrap_or(0));
                    let text = effective_options.get(idx).cloned().unwrap_or_default();
                    Some((id.clone(), DialogValue::Choice { index: idx, text }))
                }
            }
            DialogControl::Color { id, default, .. } => {
                let val = self.color_values.get(id).copied().unwrap_or(*default);
                Some((id.clone(), DialogValue::Color(val)))
            }
            DialogControl::HostPicker { id, default, .. }
            | DialogControl::TextArea { id, default, .. } => {
                let val = self.text_values.get(id).unwrap_or(default).clone();
                Some((id.clone(), DialogValue::Text(val)))
            }
            DialogControl::CadColorPicker { id, default, .. } => {
                let val = current_cad_color(&self.text_values, id, *default);
                Some((id.clone(), DialogValue::CadColor(val)))
            }
            DialogControl::FilePicker {
                id, default_path, ..
            }
            | DialogControl::FolderPicker {
                id, default_path, ..
            } => {
                let val = self
                    .file_values
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| default_path.clone());
                Some((id.clone(), DialogValue::FilePath(val)))
            }
            DialogControl::Table { id, rows, .. } | DialogControl::TypedTable { id, rows, .. } => {
                let val = self
                    .table_values
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| rows.clone());
                Some((id.clone(), DialogValue::Table(val)))
            }
            DialogControl::Fields { id, controls, .. } => {
                let mut field_map = HashMap::new();
                self.collect_controls_into(controls, &mut field_map);
                Some((id.clone(), DialogValue::Fields(field_map)))
            }
        }
    }

    fn collect_controls_into(
        &self,
        ctrls: &[DialogControl],
        map: &mut HashMap<String, DialogValue>,
    ) {
        for control in ctrls {
            match control {
                DialogControl::Row { controls, .. }
                | DialogControl::Column { controls, .. }
                | DialogControl::Sized { controls, .. }
                | DialogControl::Scroll { controls, .. }
                | DialogControl::Popup { controls, .. } => {
                    self.collect_controls_into(controls, map);
                }
                DialogControl::Tabs { id, pages, .. } => {
                    self.collect_controls_into(pages, map);
                    if let Some((_, val)) = self.collect_control_value(control) {
                        map.insert(id.clone(), val);
                    }
                }
                _ => {
                    if let Some((id, val)) = self.collect_control_value(control) {
                        map.insert(id, val);
                    }
                }
            }
        }
    }

    /// Collect all current values into a submitted `DialogResponse`.
    pub fn collect_response(&self) -> DialogResponse {
        let mut map = HashMap::new();

        for row in &self.def.rows {
            self.collect_controls_into(&row.controls, &mut map);
        }

        DialogResponse::Submitted(map)
    }

    pub fn find_table_col_count(&self, table_id: &str) -> usize {
        fn find_cols(ctrls: &[DialogControl], tid: &str) -> Option<usize> {
            for c in ctrls {
                match c {
                    DialogControl::Table { id, headers, .. }
                    | DialogControl::TypedTable { id, headers, .. }
                        if id == tid =>
                    {
                        return Some(headers.len());
                    }
                    DialogControl::Fields { controls, .. }
                    | DialogControl::Row { controls, .. }
                    | DialogControl::Column { controls, .. }
                    | DialogControl::Sized { controls, .. }
                    | DialogControl::Scroll { controls, .. }
                    | DialogControl::Tabs {
                        pages: controls, ..
                    }
                    | DialogControl::Popup { controls, .. } => {
                        if let Some(n) = find_cols(controls, tid) {
                            return Some(n);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        for r in &self.def.rows {
            if let Some(n) = find_cols(&r.controls, table_id) {
                return n;
            }
        }
        1
    }

    fn has_table_control(&self) -> bool {
        fn check_ctrls(ctrls: &[DialogControl]) -> bool {
            ctrls.iter().any(|c| match c {
                DialogControl::Table { .. } | DialogControl::TypedTable { .. } => true,
                DialogControl::Fields { controls, .. }
                | DialogControl::Row { controls, .. }
                | DialogControl::Column { controls, .. }
                | DialogControl::Sized { controls, .. }
                | DialogControl::Scroll { controls, .. }
                | DialogControl::Tabs {
                    pages: controls, ..
                }
                | DialogControl::Popup { controls, .. } => check_ctrls(controls),
                _ => false,
            })
        }
        self.def.rows.iter().any(|r| check_ctrls(&r.controls))
    }

    /// Render the dialog into native iced widgets.
    pub fn view<'a>(&'a self) -> Element<'a, Message> {
        self.view_sized(crate::ui::modal::ModalSizing::INTRINSIC)
    }

    /// The dialog laid out for one modal sizing pass. In the fill pass (the frame is capped by the
    /// window) the rows scroll and the OK/Cancel row stays visible, so a dialog taller than the
    /// window never hides its fields or its buttons.
    pub fn view_sized<'a>(&'a self, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
        let mut body = column![].spacing(10);

        for r in &self.def.rows {
            let mut row_widget = row![].spacing(12);
            match r.align_v {
                Some(VerticalAlign::Top) => {
                    row_widget = row_widget.align_y(iced::alignment::Vertical::Top);
                }
                Some(VerticalAlign::Middle) => {
                    row_widget = row_widget.align_y(iced::alignment::Vertical::Center);
                }
                Some(VerticalAlign::Bottom) => {
                    row_widget = row_widget.align_y(iced::alignment::Vertical::Bottom);
                }
                None => {
                    row_widget = row_widget.align_y(iced::Alignment::Center);
                }
            }

            let mut any_visible = false;
            for control in &r.controls {
                if control
                    .id()
                    .is_some_and(|id| self.hidden_controls.contains(id))
                {
                    continue;
                }
                any_visible = true;
                let control_element = self.as_form_view().view_control_inner(control, false);
                row_widget = row_widget.push(control_element);
            }
            if !any_visible && !r.controls.is_empty() {
                continue;
            }

            let row_container: Element<'a, Message> = match r.align_h {
                Some(HorizontalAlign::Left) => container(row_widget)
                    .width(Fill)
                    .align_x(iced::alignment::Horizontal::Left)
                    .into(),
                Some(HorizontalAlign::Center) => container(row_widget)
                    .width(Fill)
                    .align_x(iced::alignment::Horizontal::Center)
                    .into(),
                Some(HorizontalAlign::Right) => container(row_widget)
                    .width(Fill)
                    .align_x(iced::alignment::Horizontal::Right)
                    .into(),
                None => row_widget.into(),
            };

            body = body.push(row_container);
        }

        let mut actions = row![
            Space::new().width(Fill),
            // Not the default button: the plugin API says that Enter does
            // nothing in a field that does not report it.
            crate::ui::style::form::dialog_button_styled(
                &self.def.submit_label,
                Message::PluginDialog(PluginDialogMsg::Submit),
                iced::widget::button::primary,
            ),
        ];

        if !self.def.cancel_label.trim().is_empty() {
            actions = actions.push(dialog_button(
                &self.def.cancel_label,
                Message::PluginDialog(PluginDialogMsg::Cancel),
                false,
            ));
        }

        let actions = actions.spacing(8).align_y(iced::Alignment::Center);

        let default_width = if self.has_table_control() {
            560.0
        } else {
            460.0
        };
        let dialog_w = self.def.width.unwrap_or(default_width);

        let fill = sizing.height == Length::Fill;
        let body: Element<'a, Message> = if fill {
            scrollable(container(body).padding(iced::Padding::ZERO.right(10)))
                .height(Length::Fill)
                .into()
        } else {
            body.into()
        };
        let layout = column![body, Space::new().height(6), actions]
            .spacing(12)
            .padding(14)
            .width(Length::Fixed(dialog_w));
        if fill {
            layout.height(Length::Fill).into()
        } else {
            layout.into()
        }
    }

    fn as_form_view(&self) -> FormControlView<'_> {
        FormControlView {
            panel_id: None,
            text_values: &self.text_values,
            bool_values: &self.bool_values,
            choice_values: &self.choice_values,
            multi_choice_values: &self.multi_choice_values,
            color_values: &self.color_values,
            file_values: &self.file_values,
            table_values: &self.table_values,
            collapsed_sections: &self.collapsed_sections,
            disabled_controls: &self.disabled_controls,
            row_colors: &self.row_colors,
            list_trees: &self.list_trees,
            panel_def: None,
            placeholders: &self.def.placeholders,
            tooltips: &self.def.tooltips,
            hidden_controls: &self.hidden_controls,
            dynamic_choice_options: &self.dynamic_choice_options,
            search_choices: &self.search_choices,
            host_pickers: &self.host_pickers,
            text_areas: &self.text_areas,
            table_sorts: &self.table_sorts,
            column_widths: &self.def.column_widths,
            sortable_tables: &self.def.sortable_tables,
            sketches: &self.sketches,
            maps: Some(&self.maps),
            marks: &self.marks,
            submits: &self.def.submits,
            steps: &self.def.steps,
            pointer: &self.def.pointer,
            svg_handles: &self.svg_handles,
            open_calendar: &self.open_calendar,
            host_tables: None,
        }
    }
}


/// Plugin dialogs: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PluginDialogMsg {
    /// Live text change in a plugin modal dialog control.
    TextChange(String, String),
    /// Enter in a text field that reports it (API v94).
    FieldSubmit(String),
    /// Checkbox toggle in a plugin modal dialog control.
    BoolToggle(String, bool),
    /// The mark of a list row (API v92): row, on.
    RowMark(String, bool),
    /// Dropdown choice selection in a plugin modal dialog control.
    ChoiceSelect(String, usize),
    /// Numeric slider drag in a plugin modal dialog control (API v37).
    SliderChange(String, f64),
    /// ListBox row click in a plugin modal dialog control (API v37).
    ListSelect(String, usize),
    /// A right-click on a ListBox row (API v90).
    ListRightClick(String, usize),
    /// A click on the triangle of a tree row of a ListBox (API v90).
    ListToggle(String, usize),
    /// Color selection change in a plugin modal dialog control.
    ColorChange(String, [u8; 3]),
    /// User clicked Browse on a file picker control in a plugin modal dialog.
    FilePick(String),
    /// File chosen from OS dialog for a file picker control.
    FilePicked(String, Option<std::path::PathBuf>),
    /// Live text edit in a file picker text input in a plugin modal dialog.
    FileTextChange(String, String),
    /// The calendar of a date field in a plugin modal dialog (API v33).
    Date(String, crate::ui::window::date_field::DateMsg),
    /// Table cell text change in a plugin modal dialog.
    TableCellChange(String, usize, usize, String),
    /// Copy a cell to its whole column from the context menu: table, row, column.
    TableFillColumn(String, usize, usize),
    /// Add empty row to a table in a plugin modal dialog.
    TableAddRow(String),
    /// Remove a row from a table in a plugin modal dialog.
    TableRemoveRow(String, usize),
    /// A host name picker's list opens (api v61): the application reads
    /// the drawing's names of the table.
    HostPickerOpen(ocs_plugin_api::dialog::HostTable),
    /// Opens or closes a drawing colour field's list (api v61).
    CadColorToggle(String),
    /// A drawing colour picked in a colour field (api v61).
    CadColorPick(String, ocs_plugin_api::dialog::CadColor),
    /// The user's typing, cursor move or selection in a text area (api v62).
    TextAreaAction(String, iced::widget::text_editor::Action),
    /// A header click sorting a table's rows on screen (api v63): table,
    /// column.
    TableSort(String, usize),
    /// A press on a table row (API v58): table, row index in the rows the
    /// plugin sent. The application tells a click from a double click.
    TableRowClick(String, usize),
    /// Collapse / expand toggle for a property fields section.
    SectionToggle(String),
    /// Submit / OK clicked in a plugin modal dialog.
    Submit,
    /// Cancel clicked in a plugin modal dialog.
    Cancel,
    ButtonClick(String, Option<String>),
    ControlEvent(String, String, Option<ocs_plugin_api::dialog::DialogValue>),
}

impl PluginDialogMsg {
    /// The control this message uses, for the messages that a client of the
    /// automation API can cause.
    pub fn used_control(&self) -> Option<&str> {
        match self {
            Self::ButtonClick(id, ..)
            | Self::ControlEvent(id, ..)
            | Self::TextChange(id, ..)
            | Self::FieldSubmit(id)
            | Self::FileTextChange(id, ..)
            | Self::BoolToggle(id, ..)
            | Self::RowMark(id, ..)
            | Self::ChoiceSelect(id, ..)
            | Self::ListSelect(id, ..)
            | Self::SliderChange(id, ..)
            | Self::ColorChange(id, ..)
            | Self::CadColorPick(id, ..) => Some(id),
            Self::Submit => Some(ocs_plugin_api::dialog::CONFIRM_ID),
            _ => None,
        }
    }
}

/// A number typed into a plugin's number box: a plain number with
/// arithmetic (`=3/2`). The control carries no unit, so a unit name is
/// refused; a plugin's label names its own unit.
/// The iced width of a [`DialogControl::Sized`], for dialogs and panels.
pub(crate) fn sized_width(width: ocs_plugin_api::dialog::ControlWidth) -> Length {
    match width {
        ocs_plugin_api::dialog::ControlWidth::Fixed(w) => Length::Fixed(w.max(0.0)),
        ocs_plugin_api::dialog::ControlWidth::Fill(share) => Length::FillPortion(share.max(1)),
    }
}

/// `stack` in a [`DialogControl::Scroll`]: as tall as it needs, at most
/// `max_height`, then with a scrollbar beside it.
pub(crate) fn scrolled<'a>(
    stack: impl Into<Element<'a, Message>>,
    max_height: f32,
) -> Element<'a, Message> {
    use crate::ui::style::kit_metrics as km;
    let bar = scrollable::Scrollbar::new()
        .width(km::SCROLLBAR_W)
        .scroller_width(km::SCROLL_THUMB_W)
        .spacing(km::TOOL_GAP);
    scrollable(stack)
        .direction(scrollable::Direction::Vertical(bar))
        .style(crate::ui::kit::scroll_style)
        .width(Fill)
        // The inner `max` also takes a height that is no number.
        .height(Length::Shrink.max(max_height.max(24.0)))
        .into()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod host_pickers_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod list_row_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod map_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod open_state_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod row_click_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod search_choice_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod sketch_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod table_columns_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tabs_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod wheel_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod text_area_tests;

#[cfg(test)]
mod tests;

impl PluginDialogState {
    /// The field that reports Enter and still holds text: Escape empties
    /// it before it closes the dialog.
    pub fn field_to_empty(&self) -> Option<String> {
        let holds_text = |id: &&String| {
            !self.hidden_controls.contains(*id)
                && !self.disabled_controls.contains(*id)
                && self.text_values.get(*id).is_some_and(|text| !text.is_empty())
        };
        self.def.submits.iter().find(holds_text).cloned()
    }

    /// What the preview `id` reports of the pointer now.
    pub fn pointer_use(&self, id: &str) -> Option<ocs_plugin_api::dialog::PointerUse> {
        let off = self.hidden_controls.contains(id) || self.disabled_controls.contains(id);
        self.def.pointer.get(id).copied().filter(|_| !off)
    }

    /// Applies a message that only edits the dialog's values. Answers the
    /// event its plugin is sent (control, action, value), if any, or hands
    /// the message back when it needs the application.
    pub fn edit(
        &mut self,
        msg: PluginDialogMsg,
    ) -> Result<Option<(String, &'static str, Option<DialogValue>)>, PluginDialogMsg> {
        let event = match msg {
            PluginDialogMsg::FieldSubmit(id) => {
                // The keys before it went out as `change` one by one.
                let text = self.text_values.get(&id).cloned().map(DialogValue::Text);
                let path = || self.file_values.get(&id).cloned().map(DialogValue::FilePath);
                let value = text.or_else(path);
                (id, crate::ui::window::plugin_panel::SUBMIT, value)
            }
            // Each edit reaches the plugin as a "change", as a panel's text
            // field and a dialog's file field already report it, so it can
            // follow the input (filter a list, check a name). A Number field
            // reports its text as typed, partial or not.
            PluginDialogMsg::TextChange(id, val) => {
                self.text_values.insert(id.clone(), val.clone());
                (id, "change", Some(DialogValue::Text(val)))
            }
            PluginDialogMsg::BoolToggle(id, val) => {
                // Opening a popup closes the dialog's other ones.
                if val {
                    for row in &self.def.rows {
                        for other in popup_ids(&row.controls) {
                            if other != id {
                                self.bool_values.insert(other, false);
                            }
                        }
                    }
                }
                self.bool_values.insert(id.clone(), val);
                (id, "toggle", Some(DialogValue::Bool(val)))
            }
            PluginDialogMsg::RowMark(id, on) => {
                self.bool_values.insert(id.clone(), on);
                (id, "change", Some(DialogValue::Bool(on)))
            }
            PluginDialogMsg::ChoiceSelect(id, index) => {
                self.choice_values.insert(id.clone(), index);
                let text = self.choice_option_text(&id, index);
                (id, "change", Some(DialogValue::Choice { index, text }))
            }
            PluginDialogMsg::SliderChange(id, val) => {
                self.text_values.insert(id.clone(), val.to_string());
                (id, "change", Some(DialogValue::Number(val)))
            }
            PluginDialogMsg::ColorChange(id, rgb) => {
                self.color_values.insert(id.clone(), rgb);
                (id, "change", Some(DialogValue::Color(rgb)))
            }
            PluginDialogMsg::TableSort(id, column) => {
                self.table_sorts.toggle(&id, column);
                return Ok(None);
            }
            PluginDialogMsg::TextAreaAction(id, action) => {
                let Some(text) = self.text_areas.perform(&id, action) else {
                    return Ok(None);
                };
                self.text_values.insert(id.clone(), text.clone());
                (id, "change", Some(DialogValue::Text(text)))
            }
            PluginDialogMsg::CadColorToggle(id) => {
                self.host_pickers.toggle_color(&id);
                return Ok(None);
            }
            PluginDialogMsg::CadColorPick(id, color) => {
                self.host_pickers.close_color();
                self.text_values.insert(id.clone(), color.to_string());
                (id, "change", Some(DialogValue::CadColor(color)))
            }
            PluginDialogMsg::TableCellChange(id, row, col, val) => {
                if let Some(cell) = self
                    .table_values
                    .get_mut(&id)
                    .and_then(|rows| rows.get_mut(row))
                    .and_then(|r| r.get_mut(col))
                {
                    *cell = val;
                }
                return Ok(None);
            }
            PluginDialogMsg::TableFillColumn(id, row, col) => {
                if let Some(rows) = self.table_values.get_mut(&id) {
                    fill_table_column(rows, row, col);
                }
                return Ok(None);
            }
            PluginDialogMsg::TableAddRow(id) => {
                let col_count = self.find_table_col_count(&id);
                if let Some(rows) = self.table_values.get_mut(&id) {
                    rows.push(vec![String::new(); col_count]);
                }
                (id, "add_row", None)
            }
            PluginDialogMsg::TableRemoveRow(id, row_idx) => {
                if let Some(rows) = self.table_values.get_mut(&id) {
                    if row_idx < rows.len() {
                        rows.remove(row_idx);
                    }
                }
                (id, "remove_row", Some(DialogValue::Number(row_idx as f64)))
            }
            PluginDialogMsg::SectionToggle(id) => {
                if !self.collapsed_sections.remove(&id) {
                    self.collapsed_sections.insert(id);
                }
                return Ok(None);
            }
            PluginDialogMsg::FileTextChange(id, val) => {
                self.file_values.insert(id.clone(), val.clone());
                (id, "change", Some(DialogValue::FilePath(val)))
            }
            other => return Err(other),
        };
        Ok(Some(event))
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::plugin_number;

    #[test]
    fn a_plugin_number_takes_arithmetic_but_no_unit() {
        assert_eq!(plugin_number("=3/2"), Some(1.5));
        assert_eq!(plugin_number(" 200 "), Some(200.0));
        assert_eq!(plugin_number("2m"), None);
    }
}
