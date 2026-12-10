//! Native modal dialog renderer for declarative plugin dialogs.
//!
//! Renders arbitrary `DialogDef` structures declared by plugins into native iced
//! widget trees with rows, columns, inputs, checkboxes, pick lists, and buttons,
//! matching the OpenCADStudio design system and theme.

use iced::widget::{
    Space, button, checkbox, column, container, mouse_area, pick_list, row, rule, scrollable,
    slider, text, text_input,
};
use iced::{Element, Fill, Length, Theme};
use ocs_plugin_api::dialog::{
    ButtonStyle, DialogControl, DialogDef, DialogResponse, DialogValue, HorizontalAlign,
    TableColumnKind, TextStyle, VerticalAlign,
};
use std::collections::{HashMap, HashSet};

use crate::ui::message::Message;
use crate::ui::style::form::{button_style, dialog_button, dimmable_field_style, form_radio};
use crate::ui::window::plugin_panel::PluginPanelMsg;

/// Height cap of a long table's scroll box in a plugin dialog.
const TABLE_MAX_HEIGHT_PX: f32 = 420.0;
/// Tables up to this many rows take their natural height.
const TABLE_SHRINK_ROWS: usize = 14;

/// State backing an active declarative plugin modal dialog.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginDialogState {
    pub def: DialogDef,
    pub tab_id: Option<u64>,
    pub plugin_id: Option<String>,
    pub command_id: Option<u64>,
    pub text_values: HashMap<String, String>,
    pub bool_values: HashMap<String, bool>,
    pub choice_values: HashMap<String, usize>,
    pub multi_choice_values: HashMap<String, Vec<usize>>,
    pub color_values: HashMap<String, [u8; 3]>,
    pub file_values: HashMap<String, String>,
    pub table_values: HashMap<String, Vec<Vec<String>>>,
    pub collapsed_sections: HashSet<String>,
    pub disabled_controls: HashSet<String>,
    pub hidden_controls: HashSet<String>,
    pub dynamic_choice_options: HashMap<String, Vec<String>>,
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

/// What the Browse button of a dialog or panel path field picks.
#[derive(Debug, Clone, PartialEq)]
pub enum PickTarget {
    /// A file (`FilePicker`): saved or opened, with its extension filter.
    File { save: bool, extensions: Vec<String> },
    /// A folder (`FolderPicker`, API v32).
    Folder,
}

/// The pick target of path field `id` among `controls`, searching rows,
/// columns and field groups.
pub fn pick_target(controls: &[DialogControl], id: &str) -> Option<PickTarget> {
    controls.iter().find_map(|c| match c {
        DialogControl::FilePicker {
            id: cid,
            extensions,
            save,
            ..
        } if cid == id => Some(PickTarget::File {
            save: *save,
            extensions: extensions.clone(),
        }),
        DialogControl::FolderPicker { id: cid, .. } if cid == id => Some(PickTarget::Folder),
        DialogControl::Fields { controls, .. }
        | DialogControl::Row { controls, .. }
        | DialogControl::Column { controls, .. } => pick_target(controls, id),
        _ => None,
    })
}

/// Open the system's dialog for `target`, starting in `start` where that is a
/// folder. A browser picks files only, so a folder pick there gives nothing.
pub async fn pick_path(
    target: PickTarget,
    start: Option<std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    match target {
        PickTarget::File { save, extensions } => {
            let mut dialog = rfd::AsyncFileDialog::new();
            if !extensions.is_empty() {
                let ext_strs: Vec<&str> = extensions.iter().map(|s| s.as_str()).collect();
                dialog = dialog.add_filter("Files", &ext_strs);
            }
            let handle = if save {
                dialog.save_file().await
            } else {
                dialog.pick_file().await
            };
            handle.map(|h| crate::sys::handle_path(&h))
        }
        #[cfg(target_arch = "wasm32")]
        PickTarget::Folder => {
            let _ = start;
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        PickTarget::Folder => {
            let mut dialog = rfd::AsyncFileDialog::new();
            if let Some(dir) = start.filter(|d| d.is_dir()) {
                dialog = dialog.set_directory(dir);
            }
            dialog
                .pick_folder()
                .await
                .map(|h| crate::sys::handle_path(&h))
        }
    }
}

/// Shared helper to apply `DialogValue` updates to dialog or panel control state maps.
#[allow(clippy::too_many_arguments)]
pub fn apply_control_value_updates(
    values: HashMap<String, DialogValue>,
    text_values: &mut HashMap<String, String>,
    bool_values: &mut HashMap<String, bool>,
    choice_values: &mut HashMap<String, usize>,
    multi_choice_values: &mut HashMap<String, Vec<usize>>,
    color_values: &mut HashMap<String, [u8; 3]>,
    file_values: &mut HashMap<String, String>,
    table_values: &mut HashMap<String, Vec<Vec<String>>>,
    disabled_controls: &mut HashSet<String>,
    hidden_controls: &mut HashSet<String>,
    dynamic_choice_options: &mut HashMap<String, Vec<String>>,
) {
    for (k, v) in values {
        match v {
            DialogValue::Text(s) => {
                text_values.insert(k, s);
            }
            DialogValue::Number(n) => {
                text_values.insert(k, n.to_string());
            }
            DialogValue::Bool(b) => {
                if !b && table_values.contains_key(&k) {
                    table_values.insert(k.clone(), Vec::new());
                }
                bool_values.insert(k, b);
            }
            DialogValue::Choice { index, .. } => {
                if multi_choice_values.contains_key(&k) {
                    multi_choice_values.insert(k, vec![index]);
                } else {
                    choice_values.insert(k, index);
                }
            }
            DialogValue::MultiChoice { indices, .. } => {
                multi_choice_values.insert(k, indices);
            }
            DialogValue::ChoiceOptions {
                options,
                selected_index,
            } => {
                if multi_choice_values.contains_key(&k) {
                    if options.is_empty() {
                        multi_choice_values.insert(k.clone(), Vec::new());
                    } else {
                        multi_choice_values
                            .insert(k.clone(), vec![selected_index.min(options.len() - 1)]);
                    }
                } else {
                    choice_values.insert(k.clone(), selected_index);
                }
                dynamic_choice_options.insert(k, options);
            }
            DialogValue::Color(c) => {
                color_values.insert(k, c);
            }
            DialogValue::FilePath(f) => {
                file_values.insert(k, f);
            }
            DialogValue::Table(rows) => {
                table_values.insert(k, rows);
            }
            DialogValue::Enabled(en) => {
                let id = k.strip_suffix(":enabled").unwrap_or(&k);
                if en {
                    disabled_controls.remove(id);
                } else {
                    disabled_controls.insert(id.to_string());
                }
            }
            DialogValue::Visible(vis) => {
                let id = k.strip_suffix(":visible").unwrap_or(&k);
                if vis {
                    hidden_controls.remove(id);
                } else {
                    hidden_controls.insert(id.to_string());
                }
            }
            DialogValue::Fields(map) => {
                apply_control_value_updates(
                    map,
                    text_values,
                    bool_values,
                    choice_values,
                    multi_choice_values,
                    color_values,
                    file_values,
                    table_values,
                    disabled_controls,
                    hidden_controls,
                    dynamic_choice_options,
                );
            }
        }
    }
}

/// Recursively look up a static choice option label by control ID and option index.
pub fn find_choice_option_in_controls(
    controls: &[DialogControl],
    control_id: &str,
    idx: usize,
) -> Option<String> {
    for c in controls {
        match c {
            DialogControl::Choice { id, options, .. }
            | DialogControl::RadioGroup { id, options, .. }
            | DialogControl::ListBox { id, options, .. }
                if id == control_id =>
            {
                return options.get(idx).cloned();
            }
            DialogControl::Row { controls: sub, .. }
            | DialogControl::Column { controls: sub, .. }
            | DialogControl::Fields { controls: sub, .. } => {
                if let Some(found) = find_choice_option_in_controls(sub, control_id, idx) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// Returns whether a `ListBox` control with `control_id` has `multi_select == true`.
pub fn is_listbox_multi_select(controls: &[DialogControl], control_id: &str) -> bool {
    for c in controls {
        match c {
            DialogControl::ListBox {
                id, multi_select, ..
            } if id == control_id => return *multi_select,
            DialogControl::Row { controls: sub, .. }
            | DialogControl::Column { controls: sub, .. }
            | DialogControl::Fields { controls: sub, .. } => {
                if is_listbox_multi_select(sub, control_id) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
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
                | DialogControl::HostPagedTable { .. } => {}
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
                DialogControl::Row { controls, .. } | DialogControl::Column { controls, .. } => {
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

        Self {
            def,
            tab_id: None,
            plugin_id: None,
            command_id: None,
            text_values,
            bool_values,
            choice_values,
            multi_choice_values,
            color_values,
            file_values,
            table_values,
            collapsed_sections,
            disabled_controls,
            hidden_controls: HashSet::new(),
            dynamic_choice_options: HashMap::new(),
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
        *self = Self::new(self.def.clone()).with_owner(tab_id, plugin_id, command_id);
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

    pub fn update_values(&mut self, values: HashMap<String, DialogValue>) {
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
            &mut self.hidden_controls,
            &mut self.dynamic_choice_options,
        );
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
            | DialogControl::Button { .. }
            | DialogControl::StyledButton { .. }
            | DialogControl::Row { .. }
            | DialogControl::Column { .. } => None,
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
                | DialogControl::Column { controls, .. } => {
                    self.collect_controls_into(controls, map);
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
                    | DialogControl::Column { controls, .. } => {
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
                | DialogControl::Column { controls, .. } => check_ctrls(controls),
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
            dialog_button(&self.def.submit_label, Message::PluginDialog(PluginDialogMsg::Submit), true),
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
            placeholders: &self.def.placeholders,
            hidden_controls: &self.hidden_controls,
            dynamic_choice_options: &self.dynamic_choice_options,
            svg_handles: &self.svg_handles,
            open_calendar: &self.open_calendar,
            host_tables: None,
        }
    }
}

/// The message a text-like field of a dialog (`panel_id` `None`) or a
/// form panel sends for each edit.
fn text_change(panel_id: &Option<String>, id: &str) -> impl Fn(String) -> Message + 'static {
    let pid = panel_id.clone();
    let cid = id.to_string();
    move |val| match &pid {
        Some(p) => Message::PluginPanel(PluginPanelMsg::TextChange(p.clone(), cid.clone(), val)),
        None => Message::PluginDialog(PluginDialogMsg::TextChange(cid.clone(), val)),
    }
}

/// The message an edit of a table cell sends, from a dialog (`panel_id`
/// `None`) or a form panel.
fn table_cell_change(
    panel_id: &Option<String>,
    id: &str,
    row: usize,
    col: usize,
) -> impl Fn(String) -> Message + 'static {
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

/// The message a right-click on a table cell sends: fill its column.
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
/// read-only one; a dropdown for a choice. A right-click on an editable cell
/// sends `fill`.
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
        mouse_area(cell).on_right_press(fill).into()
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
    /// The hint each empty text-entry control shows, by id (api v56).
    pub placeholders: &'a HashMap<String, String>,
    pub hidden_controls: &'a HashSet<String>,
    pub dynamic_choice_options: &'a HashMap<String, Vec<String>>,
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
    /// The hint the empty text-entry control `id` shows; empty when none.
    fn hint(&self, id: &str) -> &'a str {
        self.placeholders.get(id).map_or("", String::as_str)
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

    fn view_field_item(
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
                    .style(dimmable_field_style)
                    .width(Fill)
                    .on_input_maybe((!is_disabled).then(|| text_change(&panel_id, id)));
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
                let id_clone = id.clone();
                let pid = panel_id.clone();
                let mut input = text_input(self.hint(id), current)
                    .padding([3, 6])
                    .size(12)
                    .style(dimmable_field_style);
                if !is_disabled {
                    input = input.on_input(move |val| {
                        if let Some(p) = pid.clone() {
                            Message::PluginPanel(PluginPanelMsg::TextChange(p, id_clone.clone(), val))
                        } else {
                            Message::PluginDialog(PluginDialogMsg::TextChange(id_clone.clone(), val))
                        }
                    });
                }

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
                    .style(dimmable_field_style)
                    .width(Fill);
                if !is_disabled {
                    input = input.on_input(text_change(&panel_id, id));
                }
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
                let id_clone = id.clone();
                let id_for_pick = id.clone();
                let pid = panel_id.clone();
                let pid_pick = panel_id.clone();

                let mut input = text_input(self.hint(id), current)
                    .padding([3, 6])
                    .size(12)
                    .style(dimmable_field_style);
                if !is_disabled {
                    input = input.on_input(move |val| {
                        if let Some(p) = pid.clone() {
                            Message::PluginPanel(PluginPanelMsg::FileTextChange(p, id_clone.clone(), val))
                        } else {
                            Message::PluginDialog(PluginDialogMsg::FileTextChange(id_clone.clone(), val))
                        }
                    });
                }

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
            _ => self.view_control_inner(control, parent_disabled),
        }
    }

    pub fn view_control_inner(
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
            } => styled_text(msg, *style, *align_h),
            DialogControl::Svg { id, height, .. } => svg_image(self.svg_handles.get(id), *height),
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
            DialogControl::Column {
                controls,
                align_h,
                align_v,
            } => {
                let mut col_el = column![].spacing(8);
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
                for c in controls {
                    if c.id().is_some_and(|id| self.hidden_controls.contains(id)) {
                        continue;
                    }
                    col_el = col_el.push(self.view_control_inner(c, is_disabled));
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
                    .style(dimmable_field_style)
                    .width(Fill)
                    .on_input_maybe((!is_disabled).then(|| text_change(&panel_id, id)));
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
                let id_clone = id.clone();
                let pid = panel_id.clone();
                let mut input = text_input(self.hint(id), current)
                    .padding(5)
                    .size(12)
                    .style(dimmable_field_style);
                if !is_disabled {
                    input = input.on_input(move |val| {
                        if let Some(p) = pid.clone() {
                            Message::PluginPanel(PluginPanelMsg::TextChange(p, id_clone.clone(), val))
                        } else {
                            Message::PluginDialog(PluginDialogMsg::TextChange(id_clone.clone(), val))
                        }
                    });
                }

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
                    .style(dimmable_field_style);
                if !is_disabled {
                    input = input.on_input(text_change(&panel_id, id));
                }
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
                for (idx, opt) in effective_options.iter().enumerate() {
                    let is_selected = if *multi_select {
                        multi_sel.is_some_and(|v| v.contains(&idx))
                    } else {
                        single_idx == Some(idx)
                    };
                    let cid = id.clone();
                    let pid = panel_id.clone();
                    let mut item_btn = button(text(opt.as_str()).size(12))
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
                                text_color: palette.background.base.text,
                                border: iced::Border {
                                    radius: 2.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }
                        });
                    if !is_disabled {
                        let msg = if let Some(p) = pid {
                            Message::PluginPanel(PluginPanelMsg::ListSelect(p, cid, idx))
                        } else {
                            Message::PluginDialog(PluginDialogMsg::ListSelect(cid, idx))
                        };
                        item_btn = item_btn.on_press(msg);
                    }
                    list_col = list_col.push(item_btn);
                }
                let box_h = height
                    .filter(|h| h.is_finite())
                    .unwrap_or(120.0)
                    .clamp(48.0, 360.0);
                let list_box = container(scrollable(list_col).height(Length::Fixed(box_h)))
                    .padding(4)
                    .width(Fill)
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
                    column![text(label).size(11), list_box]
                        .spacing(4)
                        .width(Fill)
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
                    .text_size(12);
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
                let id_clone = id.clone();
                let id_for_pick = id.clone();
                let pid = panel_id.clone();
                let pid_pick = panel_id.clone();

                let mut input = text_input(self.hint(id), current)
                    .padding(5)
                    .size(12)
                    .style(dimmable_field_style);
                if !is_disabled {
                    input = input.on_input(move |val| {
                        if let Some(p) = pid.clone() {
                            Message::PluginPanel(PluginPanelMsg::FileTextChange(p, id_clone.clone(), val))
                        } else {
                            Message::PluginDialog(PluginDialogMsg::FileTextChange(id_clone.clone(), val))
                        }
                    });
                }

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
                    let mut inner_items = column![].spacing(6).width(Fill);
                    for c in controls {
                        if c.id().is_some_and(|cid| self.hidden_controls.contains(cid)) {
                            continue;
                        }
                        inner_items = inner_items.push(self.view_field_item(c, is_disabled));
                    }
                    group_col = group_col.push(inner_items);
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
                for h in headers {
                    header_row = header_row.push(
                        container(text(h).size(11))
                            .padding([5, 8])
                            .width(Fill)
                            .style(|theme: &Theme| container::Style {
                                border: iced::Border {
                                    color: theme
                                        .palette()
                                        .background
                                        .neutral
                                        .color
                                        .scale_alpha(0.3),
                                    width: 1.0,
                                    radius: 0.0.into(),
                                },
                                ..Default::default()
                            }),
                    );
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
                    for (r_idx, row_cells) in rows.iter().enumerate() {
                        let mut r_widget = row![]
                            .spacing(0)
                            .align_y(iced::Alignment::Center)
                            .width(Fill);
                        for (c_idx, cell_text) in row_cells.iter().enumerate() {
                            let id_clone = id.clone();
                            let pid_cell = panel_id.clone();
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
                                .width(Fill);
                            if !is_disabled {
                                ti = ti.on_input(move |val| {
                                    if let Some(p) = pid_cell.clone() {
                                        Message::PluginPanel(PluginPanelMsg::TableCellChange(
                                            p,
                                            id_clone.clone(),
                                            r_idx,
                                            c_idx,
                                            val,
                                        ))
                                    } else {
                                        Message::PluginDialog(PluginDialogMsg::TableCellChange(
                                            id_clone.clone(),
                                            r_idx,
                                            c_idx,
                                            val,
                                        ))
                                    }
                                });
                            }

                            let cell = typed_table_cell(
                                kinds.get(c_idx),
                                cell_text,
                                ti.into(),
                                is_disabled,
                                12.0,
                                table_cell_change(&panel_id, id, r_idx, c_idx),
                                table_fill_column(&panel_id, id, r_idx, c_idx),
                            );
                            let cell_container =
                                container(cell)
                                    .width(Fill)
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
                                let bg = if r_idx % 2 == 0 {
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

                        rows_list = rows_list.push(row_container);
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

/// Formats a slider value cleanly (omitting `.0` for exact integers).
pub fn format_slider_value(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.2}")
    }
}

/// Parses every [`DialogControl::Svg`] and [`DialogControl::ImageButton`] in
/// `controls` (recursively) once, keyed by control id, so a view pass reuses
/// the handle instead of copying and hashing the document on every frame.
pub fn collect_svg_handles(
    controls: &[DialogControl],
    out: &mut HashMap<String, iced::widget::svg::Handle>,
) {
    for control in controls {
        match control {
            DialogControl::Svg { id, svg, .. }
            | DialogControl::ImageButton { id, svg, .. } => {
                out.insert(
                    id.clone(),
                    iced::widget::svg::Handle::from_memory(svg.clone().into_bytes()),
                );
            }
            DialogControl::Fields { controls, .. }
            | DialogControl::Row { controls, .. }
            | DialogControl::Column { controls, .. } => collect_svg_handles(controls, out),
            _ => {}
        }
    }
}

/// A [`DialogControl::StyledText`] (API v19), shared by dialogs and dock
/// panels. Status styles take the theme's own success/warning/danger colour,
/// adjusted in hue only as far as it needs to read on the panel surface.
pub fn styled_text<'a>(
    msg: &'a str,
    style: TextStyle,
    align_h: Option<HorizontalAlign>,
) -> Element<'a, Message> {
    let bold = iced::Font::DEFAULT.weight(iced::font::Weight::Bold);
    let mut t = match style {
        TextStyle::Normal => text(msg).size(12),
        TextStyle::Muted => text(msg).size(12).style(|theme: &Theme| text::Style {
            color: Some(crate::ui::style::readable::muted_text(theme)),
        }),
        TextStyle::Strong => text(msg).size(12).font(bold),
        TextStyle::Heading => text(msg).size(15).font(bold),
        TextStyle::Success | TextStyle::Warning | TextStyle::Danger => {
            text(msg).size(12).font(bold).style(move |theme: &Theme| {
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
    };
    match align_h {
        Some(h) => {
            t = t.align_x(match h {
                HorizontalAlign::Left => iced::alignment::Horizontal::Left,
                HorizontalAlign::Center => iced::alignment::Horizontal::Center,
                HorizontalAlign::Right => iced::alignment::Horizontal::Right,
            });
            container(t).width(Fill).into()
        }
        None => t.into(),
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


/// Plugin dialogs: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PluginDialogMsg {
    /// Live text change in a plugin modal dialog control.
    TextChange(String, String),
    /// Checkbox toggle in a plugin modal dialog control.
    BoolToggle(String, bool),
    /// Dropdown choice selection in a plugin modal dialog control.
    ChoiceSelect(String, usize),
    /// Numeric slider drag in a plugin modal dialog control (API v37).
    SliderChange(String, f64),
    /// ListBox row click in a plugin modal dialog control (API v37).
    ListSelect(String, usize),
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
    /// Set every row of a table column to one cell's value (right-click on
    /// the cell): table, row, column.
    TableFillColumn(String, usize, usize),
    /// Add empty row to a table in a plugin modal dialog.
    TableAddRow(String),
    /// Remove a row from a table in a plugin modal dialog.
    TableRemoveRow(String, usize),
    /// Collapse / expand toggle for a property fields section.
    SectionToggle(String),
    /// Submit / OK clicked in a plugin modal dialog.
    Submit,
    /// Cancel clicked in a plugin modal dialog.
    Cancel,
    ButtonClick(String, Option<String>),
    ControlEvent(String, String, Option<ocs_plugin_api::dialog::DialogValue>),
}

/// A number typed into a plugin's number box: a plain number with
/// arithmetic (`=3/2`). The control carries no unit, so a unit name is
/// refused; a plugin's label names its own unit.
pub(crate) fn plugin_number(text: &str) -> Option<f64> {
    crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar)
        .ok()
        .filter(|value| value.is_finite())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod open_state_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogValue};

    /// A right-click on a cell sets its whole column to that value; a cell
    /// that is not there changes nothing.
    #[test]
    fn fill_table_column_copies_one_cell_down_its_column() {
        let mut rows = vec![
            vec!["P1".to_string(), "DN50".to_string()],
            vec!["P2".to_string(), "DN80".to_string()],
            vec!["P3".to_string()],
        ];
        fill_table_column(&mut rows, 1, 1);
        assert_eq!(rows[0][1], "DN80");
        assert_eq!(rows[1][1], "DN80");
        assert_eq!(rows[2], vec!["P3".to_string()]);
        let before = rows.clone();
        fill_table_column(&mut rows, 2, 1);
        assert_eq!(rows, before);
    }

    #[test]
    fn dialog_state_update_values_inplace() {
        let def = DialogDef::new("Test Dialog")
            .with_control(DialogControl::Text {
                id: "status".to_string(),
                label: "Status:".to_string(),
                default: "Initial".to_string(),
            })
            .with_control(DialogControl::Table {
                id: "scripts".to_string(),
                label: Some("Startup Scripts".to_string()),
                headers: vec!["Path".to_string()],
                rows: vec![],
                allow_add: true,
                allow_delete: true,
            })
            .with_control(DialogControl::Choice {
                id: "category".to_string(),
                label: "Category:".to_string(),
                options: vec!["Cat 1".to_string(), "Cat 2".to_string()],
                default_index: 0,
            })
            .with_control(DialogControl::Fields {
                id: "nested_group".to_string(),
                title: Some("Group".to_string()),
                controls: vec![DialogControl::Choice {
                    id: "nested_choice".to_string(),
                    label: "Nested:".to_string(),
                    options: vec!["Static A".to_string(), "Static B".to_string()],
                    default_index: 0,
                }],
                collapsed: false,
            })
            .with_control(DialogControl::Button {
                id: "apply_btn".to_string(),
                label: "Apply".to_string(),
                action: Some("apply".to_string()),
                align_h: None,
                width: None,
            });

        let mut state = PluginDialogState::new(def);
        assert_eq!(state.text_values.get("status").unwrap(), "Initial");
        assert_eq!(state.table_values.get("scripts").unwrap().len(), 0);
        assert_eq!(*state.choice_values.get("category").unwrap(), 0);
        assert!(!state.disabled_controls.contains("apply_btn"));
        assert_eq!(state.choice_option_text("category", 1), "Cat 2");
        assert_eq!(state.choice_option_text("nested_choice", 1), "Static B");

        let mut updates = HashMap::new();
        updates.insert(
            "status".to_string(),
            DialogValue::Text("Updated Status".to_string()),
        );
        updates.insert(
            "scripts".to_string(),
            DialogValue::Table(vec![vec!["C:/path/script1.lsp".to_string()]]),
        );
        updates.insert(
            "category".to_string(),
            DialogValue::ChoiceOptions {
                options: vec![
                    "Opt A".to_string(),
                    "Opt B".to_string(),
                    "Opt C".to_string(),
                ],
                selected_index: 2,
            },
        );
        updates.insert("apply_btn".to_string(), DialogValue::Enabled(false));
        updates.insert("scripts:visible".to_string(), DialogValue::Visible(true));
        updates.insert("advanced_section".to_string(), DialogValue::Visible(false));

        state.update_values(updates);

        assert_eq!(state.text_values.get("status").unwrap(), "Updated Status");
        let table = state.table_values.get("scripts").unwrap();
        assert_eq!(table.len(), 1);
        assert_eq!(table[0][0], "C:/path/script1.lsp");
        assert_eq!(*state.choice_values.get("category").unwrap(), 2);
        assert_eq!(
            state.dynamic_choice_options.get("category").unwrap(),
            &vec![
                "Opt A".to_string(),
                "Opt B".to_string(),
                "Opt C".to_string()
            ]
        );
        assert_eq!(state.choice_option_text("category", 2), "Opt C");
        assert!(state.disabled_controls.contains("apply_btn"));
        assert!(!state.hidden_controls.contains("scripts"));
        assert!(state.hidden_controls.contains("advanced_section"));

        let res_map = state.collect_response_map();
        assert_eq!(
            res_map.get("status"),
            Some(&DialogValue::Text("Updated Status".to_string()))
        );
        assert_eq!(
            res_map.get("category"),
            Some(&DialogValue::Choice {
                index: 2,
                text: "Opt C".to_string()
            })
        );
    }

    #[test]
    fn panel_state_shares_update_values_and_choice_lookup() {
        use crate::ui::window::plugin_panel::PluginPanelState;
        use ocs_plugin_api::dialog::PanelDef;

        let def = PanelDef::new("my_panel", "My Panel").with_control(DialogControl::Fields {
            id: "sec1".to_string(),
            title: Some("Section".to_string()),
            controls: vec![
                DialogControl::Choice {
                    id: "p_choice".to_string(),
                    label: "Choice".to_string(),
                    options: vec!["One".to_string(), "Two".to_string()],
                    default_index: 0,
                },
                DialogControl::Button {
                    id: "p_btn".to_string(),
                    label: "Click".to_string(),
                    action: None,
                    align_h: None,
                    width: None,
                },
            ],
            collapsed: false,
        });

        let mut panel = PluginPanelState::from_def(def);
        assert_eq!(panel.choice_option_text("p_choice", 1), "Two");
        assert!(!panel.disabled_controls.contains("p_btn"));
        assert!(!panel.hidden_controls.contains("p_choice"));

        let mut updates = HashMap::new();
        updates.insert(
            "p_choice".to_string(),
            DialogValue::ChoiceOptions {
                options: vec!["Alpha".to_string(), "Beta".to_string()],
                selected_index: 1,
            },
        );
        updates.insert("p_btn:enabled".to_string(), DialogValue::Enabled(false));
        updates.insert("p_choice:visible".to_string(), DialogValue::Visible(false));
        panel.update_values(updates);

        assert_eq!(panel.choice_option_text("p_choice", 1), "Beta");
        assert!(panel.disabled_controls.contains("p_btn"));
        assert!(panel.hidden_controls.contains("p_choice"));
    }

    /// A folder field (API v32) holds its path like a file field and
    /// answers it as a `FilePath`; its Browse button picks a folder, found
    /// inside rows and field groups too.
    #[test]
    fn a_folder_picker_holds_its_path_and_picks_a_folder() {
        let folder = DialogControl::FolderPicker {
            id: "out".to_string(),
            label: "Folder".to_string(),
            default_path: "/plots".to_string(),
        };
        let file = DialogControl::FilePicker {
            id: "src".to_string(),
            label: "File".to_string(),
            default_path: String::new(),
            filter_name: "Drawings".to_string(),
            extensions: vec!["dwg".to_string()],
            save: true,
        };
        let row = DialogControl::row(vec![file, folder]);
        let mut state = PluginDialogState::new(DialogDef::new("Export").with_control(row.clone()));
        assert_eq!(state.file_values.get("out").unwrap(), "/plots");
        state
            .file_values
            .insert("out".to_string(), "/plots/2026".to_string());
        assert_eq!(
            state.collect_response_map().get("out"),
            Some(&DialogValue::FilePath("/plots/2026".to_string()))
        );

        let controls = [DialogControl::Fields {
            id: "paths".to_string(),
            title: None,
            controls: vec![row],
            collapsed: false,
        }];
        assert_eq!(pick_target(&controls, "out"), Some(PickTarget::Folder));
        assert_eq!(
            pick_target(&controls, "src"),
            Some(PickTarget::File {
                save: true,
                extensions: vec!["dwg".to_string()],
            })
        );
        assert_eq!(pick_target(&controls, "paths"), None);
    }

    /// A dialog draws a folder field like a file field – its label, the
    /// path and a Browse button – and Browse asks to pick for that field.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_folder_picker_shows_its_path_and_a_browse_button() {
        use iced_test::simulator::Simulator;
        let state = PluginDialogState::new(DialogDef::new("Export").with_control(
            DialogControl::FolderPicker {
                id: "out".to_string(),
                label: "Output folder".to_string(),
                default_path: "/plots".to_string(),
            },
        ));
        let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 400.0), state.view());
        ui.find("Output folder").expect("the label");
        ui.find("/plots").expect("the path");
        ui.click("Browse...").expect("the Browse button");
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, Message::PluginDialog(PluginDialogMsg::FilePick(id)) if id == "out")),
            "{messages:?}"
        );
    }

    /// A date field's open calendar shows its month, the weekdays and the
    /// days; a click on a day asks to pick it in the field's format.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_date_fields_calendar_shows_its_month_and_picks_a_day() {
        use crate::ui::window::date_field::DateMsg;
        use iced_test::simulator::Simulator;
        let mut state =
            PluginDialogState::new(DialogDef::new("Sheet").with_control(DialogControl::Date {
                id: "issued".to_string(),
                label: "Issued".to_string(),
                default: "26.11.2026".to_string(),
                format: "DD.MM.YYYY".to_string(),
            }));
        let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 500.0), state.view());
        ui.find("26.11.2026").expect("the field");
        assert!(ui.find("November 2026").is_err(), "closed until asked");
        drop(ui);
        state.open_calendar = Some(("issued".to_string(), 2026, 11));
        let mut ui = Simulator::with_size(iced::Settings::default(), (700.0, 500.0), state.view());
        ui.find("November 2026").expect("the month");
        ui.find("Mo").expect("the weekdays");
        ui.find("30").expect("the last day");
        assert!(ui.find("31").is_err(), "November has 30 days");
        ui.click("3").expect("a day");
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(
            messages.iter().any(|m| matches!(
                m,
                Message::PluginDialog(PluginDialogMsg::Date(id, DateMsg::Pick(text)))
                    if id == "issued" && text == "03.11.2026"
            )),
            "{messages:?}"
        );
    }

    /// API v36: a row of buttons as tabs, the selected one in the primary
    /// style; every one of them clicks as a plain button does.
    #[test]
    fn a_styled_button_clicks_as_a_button() {
        use iced_test::simulator::Simulator;
        let tab = |id: &str, label: &str, style: ButtonStyle| DialogControl::StyledButton {
            id: id.to_string(),
            label: label.to_string(),
            style,
            action: None,
            align_h: None,
            width: Some(120.0),
        };
        let state =
            PluginDialogState::new(DialogDef::new("Tabs").with_control(DialogControl::row(vec![
                tab("page_files", "Files", ButtonStyle::Normal),
                tab("page_text", "Text", ButtonStyle::Primary),
                tab("page_layers", "Layers", ButtonStyle::Normal),
            ])));
        for (label, id) in [("Text", "page_text"), ("Layers", "page_layers")] {
            let mut ui =
                Simulator::with_size(iced::Settings::default(), (700.0, 300.0), state.view());
            ui.click(label).expect("the tab");
            let messages: Vec<_> = ui.into_messages().collect();
            assert!(
                messages.iter().any(|m| matches!(
                    m,
                    Message::PluginDialog(PluginDialogMsg::ButtonClick(cid, None)) if cid == id
                )),
                "{messages:?}"
            );
        }
    }

    /// A `Fields` section containing nested `Row`/`Column` containers must collect
    /// every descendant control's value into its `DialogValue::Fields` map.
    #[test]
    fn fields_with_nested_row_collects_all_child_values() {
        let def = DialogDef::new("Nested").with_control(DialogControl::Fields {
            id: "sec_dims".to_string(),
            title: Some("Dimensions".to_string()),
            collapsed: false,
            controls: vec![
                DialogControl::row(vec![
                    DialogControl::Number {
                        id: "eb_width".to_string(),
                        label: "Width".to_string(),
                        default: 250.0,
                        min: None,
                        max: None,
                        step: None,
                    },
                    DialogControl::Number {
                        id: "eb_height".to_string(),
                        label: "Height".to_string(),
                        default: 400.0,
                        min: None,
                        max: None,
                        step: None,
                    },
                ]),
                DialogControl::Slider {
                    id: "sl_opacity".to_string(),
                    label: "Opacity".to_string(),
                    default: 75.0,
                    min: 0.0,
                    max: 100.0,
                    step: Some(5.0),
                },
            ],
        });
        let state = PluginDialogState::new(def);
        let map = state.collect_response_map();
        let Some(DialogValue::Fields(sec)) = map.get("sec_dims") else {
            panic!("expected DialogValue::Fields for sec_dims, got {map:?}");
        };
        assert_eq!(sec.get("eb_width"), Some(&DialogValue::Number(250.0)));
        assert_eq!(sec.get("eb_height"), Some(&DialogValue::Number(400.0)));
        assert_eq!(sec.get("sl_opacity"), Some(&DialogValue::Number(75.0)));
    }
}

impl PluginDialogState {
    /// Applies a message that only edits the dialog's values. Answers the
    /// event its plugin is sent (control, action, value), if any, or hands
    /// the message back when it needs the application.
    pub fn edit(
        &mut self,
        msg: PluginDialogMsg,
    ) -> Result<Option<(String, &'static str, Option<DialogValue>)>, PluginDialogMsg> {
        let event = match msg {
            // Each edit reaches the plugin as a "change", as a panel's text
            // field and a dialog's file field already report it, so it can
            // follow the input (filter a list, check a name). A Number field
            // reports its text as typed, partial or not.
            PluginDialogMsg::TextChange(id, val) => {
                self.text_values.insert(id.clone(), val.clone());
                (id, "change", Some(DialogValue::Text(val)))
            }
            PluginDialogMsg::BoolToggle(id, val) => {
                self.bool_values.insert(id.clone(), val);
                (id, "toggle", Some(DialogValue::Bool(val)))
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
