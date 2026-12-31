//! Native dock panel renderer for declarative plugin palettes.
//!
//! Renders persistent dockable side panels defined by plugins into native iced
//! widget trees with title bar, collapse pins, inputs, buttons, collapsible sections,
//! and data tables, integrated with OpenCADStudio's docking system.

use iced::widget::{
    Space, button, checkbox, column, container, mouse_area, pick_list, row, scrollable, slider,
    text, text_input,
};
use iced::{Element, Fill, Length, Padding, Theme};
use ocs_plugin_api::dialog::{
    ButtonStyle, DialogControl, DialogValue, HorizontalAlign, PanelDef, PanelSnapshot, PanelStyle,
    TextStyle, VerticalAlign,
};
use ocs_plugin_api::ribbon::{IconKind, owned::OwnedIconKind};
use std::collections::{HashMap, HashSet};

use crate::ui::message::Message;
use crate::ui::dock::{Chrome, PanelId, title_bar};
use crate::ui::kit;
use crate::ui::style::form::form_radio;
use crate::ui::style::{chrome, kit_metrics as km, text as ui_text};
use crate::ui::window::plugin_dialog::{
    apply_control_value_updates, collect_svg_handles, column_width, current_cad_color,
    display_order, fill_table_column, find_choice_option_in_controls, format_slider_value, grouped,
    header_title, host_color_field, host_name_field, is_listbox_multi_select, list_row,
    list_row_content, list_tree_row, marked_input, marked_pick_list, only_in_a_dialog, preview, row_font,
    scrolled, search_field, sized_width, sketch_view, sort_message, sortable, stacked, styled_text,
    svg_image, text_area_field, typed_table_cell, ChoiceOption, FormControlView, HostPickers,
    Marks, PickerMessages, SearchChoices, Sketches, TableSorts, TextAreas, Units,
};

/// Height cap of a table's scroll box in a dock panel.
const TABLE_MAX_HEIGHT_PX: f32 = 360.0;
/// Tables up to this many rows take their natural height.
const TABLE_SHRINK_ROWS: usize = 12;

/// Per-snapshot construction budget (P1-21): a panel snapshot was a complete,
/// unrestricted clone of every typed value, raw text and full table, and a
/// plugin could grow (or register) a table whose copy dominated the runner
/// read loop on every poll. These caps bound one snapshot's form walk; each
/// truncation is reported in the snapshot's `errors`, so a truncated snapshot
/// is honestly unsuitable for submission instead of silently lying.
const MAX_SNAPSHOT_TABLE_ROWS: usize = 4096;
const MAX_SNAPSHOT_TABLE_CELLS: usize = 65_536;
const MAX_SNAPSHOT_FIELDS_DEPTH: usize = 64;
const MAX_SNAPSHOT_VALUE_LEN: usize = 64 * 1024;

/// State backing an active declarative plugin dockable side panel.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginPanelState {
    pub def: PanelDef,
    /// Transport-authenticated owner. `None` is reserved for host-side/test
    /// registrations, which cannot be read back by an IPC plugin.
    pub owner_plugin_id: Option<String>,
    pub visible: bool,
    pub text_values: HashMap<String, String>,
    pub bool_values: HashMap<String, bool>,
    pub choice_values: HashMap<String, usize>,
    pub multi_choice_values: HashMap<String, Vec<usize>>,
    pub color_values: HashMap<String, [u8; 3]>,
    pub file_values: HashMap<String, String>,
    pub table_values: HashMap<String, Vec<Vec<String>>>,
    /// Host-paged tables (api v51, S08): the display projection the host
    /// serves for each [`DialogControl::HostPagedTable`], keyed by control
    /// id. The host writes it from the pages it serves; the view only
    /// reads it — no row of the bound data reaches the panel any other way.
    pub host_tables: HashMap<String, HostTableViewState>,
    /// The direct-edit fields of api v51: the field-level reasons of the op
    /// the last cell commit ran, and its summary's key figures. Shown with
    /// the table they belong to; empty when there is nothing to show.
    pub cell_errors: Vec<ocs_plugin_api::dialog::PanelCellError>,
    pub kpis: Vec<ocs_plugin_api::dialog::PanelKpi>,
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
    /// What the user typed that the plugin may not have heard yet.
    pub typing: Typing,
    /// The display sort of each sorted table (api v63).
    pub table_sorts: TableSorts,
    /// The drawings the plugin sent its sketches since they opened (api
    /// v64).
    pub sketches: Sketches,
    /// The fields marked as wrong and the rows brought into view (api v103).
    pub marks: Marks,
    /// Parsed-once handles of the panel's [`DialogControl::Svg`] images, by
    /// control id; rebuilt with the state whenever the plugin re-registers or
    /// updates the panel definition.
    pub svg_handles: HashMap<String, iced::widget::svg::Handle>,
    /// The art of the panel's own icon, when the plugin gave one to draw.
    pub icon: Option<&'static [u8]>,
    /// The date field whose calendar is open, and the month it shows.
    pub open_calendar: crate::ui::window::date_field::OpenCalendar,
}

/// One served row of a host-paged table, as the panel shows it (api v51).
#[derive(Debug, Clone, PartialEq)]
pub struct HostTableRowView {
    /// The row's stable key: a provider-stable row identity (an object's
    /// handle text for `entity.list@1`), never a visible row number.
    pub key: String,
    /// The cell text per column, formatted by the host.
    pub cells: Vec<String>,
    /// Indentation depth: 0 for a top-level row, 1 for an expanded child
    /// row (tree rows).
    pub depth: u8,
    /// Whether the row can expand to child rows (tree rows).
    pub expandable: bool,
}

/// The host-served display state of one host-paged table (api v51): the
/// rows of the bounded window the host holds, the cell drafts, and the
/// last page fetch's outcome. The host writes it; the view reads it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HostTableViewState {
    pub rows: Vec<HostTableRowView>,
    /// Draft text of a cell being edited, keyed `"<row>:<column>"` by
    /// visible index. Only Enter commits a draft; leaving the cell — or
    /// Esc — drops it and sends nothing.
    pub drafts: HashMap<String, String>,
    /// The last page fetch's refusal reason, shown under the table.
    pub status: Option<String>,
    /// The true total of rows the bound op reports, when it does.
    pub total: Option<u64>,
    /// Whether every row has been served (no further page exists).
    pub complete: bool,
    /// The keys of the rows whose children are shown (tree rows).
    pub expanded: HashSet<String>,
}

/// The room inside the edge of a field group without a title.
const GROUP_INSET: f32 = km::GRID_INSET_L;

/// The room a heading takes above it, on top of the gap between controls:
/// the eye then sees about twice the room above it that is under it.
const HEADING_ROOM: f32 = km::ROW_H;
/// The same after a list row, which has room of its own under its text.
const HEADING_ROOM_AFTER_ROW: f32 = 10.0;

/// The height of a button that runs over the panel, and of a primary one.
const BUTTON_H: f32 = 26.0;
const PRIMARY_H: f32 = 30.0;

/// The room above and under a field without a label, on top of the gap
/// between controls.
const FIELD_ROOM: f32 = 2.0;

impl PluginPanelState {
    /// The `view` of `control` in the stack `controls`: a heading, and the
    /// first of the rows that head a group, stands clear of what it follows,
    /// unless the plugin left a blank line there.
    fn in_stack<'a>(
        &self,
        controls: &[DialogControl],
        control: &DialogControl,
        view: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let heads_group = matches!(control, DialogControl::ListRow { heads_group: true, .. });
        // Asked first: looking for the control above walks the stack, too
        // much to do for every row of a long list.
        if !(heads_group || self.opens_with_heading(control)) {
            return view;
        }
        let above = self
            .shown(controls)
            .take_while(|shown| !std::ptr::eq(*shown, control))
            .last();
        let follows_row = matches!(above, Some(DialogControl::ListRow { .. }));
        if above.is_none_or(is_blank_line) || (heads_group && follows_row) {
            return view;
        }
        let room = if follows_row { HEADING_ROOM_AFTER_ROW } else { HEADING_ROOM };
        container(view).padding(Padding::ZERO.top(room)).into()
    }

    fn shown<'a>(
        &'a self,
        controls: &'a [DialogControl],
    ) -> impl Iterator<Item = &'a DialogControl> + 'a {
        controls
            .iter()
            .filter(|control| !control.id().is_some_and(|id| self.hidden_controls.contains(id)))
    }

    fn first_shown<'a>(&'a self, controls: &'a [DialogControl]) -> Option<&'a DialogControl> {
        self.shown(controls).next()
    }

    fn opens_with_heading(&self, control: &DialogControl) -> bool {
        match control {
            DialogControl::StyledText { style, .. } => *style == TextStyle::Heading,
            DialogControl::Column { controls, .. }
            | DialogControl::Sized { controls, .. }
            | DialogControl::Scroll { controls, .. } => self
                .first_shown(controls)
                .is_some_and(|first| self.opens_with_heading(first)),
            _ => false,
        }
    }

    /// The hint the empty text-entry control `id` shows; empty when none.
    fn hint(&self, id: &str) -> &str {
        self.def.placeholders.get(id).map_or("", String::as_str)
    }

    pub fn from_def(def: PanelDef) -> Self {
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
            c: &DialogControl,
            tv: &mut HashMap<String, String>,
            bv: &mut HashMap<String, bool>,
            cv: &mut HashMap<String, usize>,
            mcv: &mut HashMap<String, Vec<usize>>,
            clrv: &mut HashMap<String, [u8; 3]>,
            fv: &mut HashMap<String, String>,
            tbv: &mut HashMap<String, Vec<Vec<String>>>,
            cs: &mut HashSet<String>,
        ) {
            match c {
                DialogControl::Text { id, default, .. }
                | DialogControl::Password { id, default, .. }
                | DialogControl::Date { id, default, .. } => {
                    tv.insert(id.clone(), default.clone());
                }
                DialogControl::Number { id, default, .. }
                | DialogControl::Slider { id, default, .. } => {
                    tv.insert(id.clone(), default.to_string());
                }
                DialogControl::Checkbox { id, default, .. } => {
                    bv.insert(id.clone(), *default);
                }
                DialogControl::ListRow { id, mark, .. } => {
                    if let Some(mark) = mark {
                        bv.insert(id.clone(), mark.is_on());
                    }
                }
                DialogControl::Choice {
                    id, default_index, ..
                }
                | DialogControl::RadioGroup {
                    id, default_index, ..
                } => {
                    cv.insert(id.clone(), *default_index);
                }
                DialogControl::ListBox {
                    id,
                    default_selected,
                    multi_select,
                    ..
                } => {
                    if *multi_select {
                        mcv.insert(id.clone(), default_selected.clone());
                    } else {
                        cv.insert(id.clone(), default_selected.first().copied().unwrap_or(0));
                    }
                }
                DialogControl::Color { id, default, .. } => {
                    clrv.insert(id.clone(), *default);
                }
                DialogControl::HostPicker { id, default, .. }
                | DialogControl::TextArea { id, default, .. } => {
                    tv.insert(id.clone(), default.clone());
                }
                DialogControl::CadColorPicker { id, default, .. } => {
                    tv.insert(id.clone(), default.to_string());
                }
                DialogControl::FilePicker {
                    id, default_path, ..
                }
                | DialogControl::FolderPicker {
                    id, default_path, ..
                } => {
                    fv.insert(id.clone(), default_path.clone());
                }
                DialogControl::Fields {
                    id,
                    controls,
                    collapsed,
                    ..
                } => {
                    if *collapsed {
                        cs.insert(id.clone());
                    }
                    for sub in controls {
                        init_control(sub, tv, bv, cv, mcv, clrv, fv, tbv, cs);
                    }
                }
                DialogControl::Table { id, rows, .. } | DialogControl::TypedTable { id, rows, .. } => {
                    tbv.insert(id.clone(), rows.clone());
                }
                DialogControl::Row {
                    controls: sub_ctrls,
                    ..
                }
                | DialogControl::Column {
                    controls: sub_ctrls,
                    ..
                }
                | DialogControl::Sized {
                    controls: sub_ctrls,
                    ..
                }
                | DialogControl::Scroll {
                    controls: sub_ctrls,
                    ..
                }
                | DialogControl::Tabs {
                    pages: sub_ctrls, ..
                }
                | DialogControl::Popup { controls: sub_ctrls, .. } => {
                    if let DialogControl::Tabs {
                        id, default_index, ..
                    } = c
                    {
                        cv.insert(id.clone(), *default_index);
                    }
                    // A popup opens closed.
                    if let DialogControl::Popup { id, .. } = c {
                        bv.insert(id.clone(), false);
                    }
                    for sub in sub_ctrls {
                        init_control(sub, tv, bv, cv, mcv, clrv, fv, tbv, cs);
                    }
                }
                DialogControl::InfoText { .. } | DialogControl::StyledText { .. } => {}
                DialogControl::Svg { .. } | DialogControl::ImageButton { .. } => {}
                // A host-paged table is display state the host serves; it
                // holds no form value of the plugin's.
                DialogControl::HostPagedTable { .. }
                | DialogControl::Sketch { .. }
                | DialogControl::Map { .. } => {}
                DialogControl::Label { id, text, .. } => {
                    tv.insert(id.clone(), text.clone());
                }
                DialogControl::Button { .. } | DialogControl::StyledButton { .. } => {}
            }
        }

        for c in &def.controls {
            init_control(
                c,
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

        let mut svg_handles = HashMap::new();
        collect_svg_handles(&def.controls, &mut svg_handles);
        let disabled_controls = def.disabled.iter().cloned().collect();
        let row_colors = def.row_colors.clone();
        let marks = Marks::new(&def.italic_rows, &def.tooltips);
        let list_trees = def.list_trees.clone();
        let icon = def.icon.clone().filter(OwnedIconKind::is_drawable_svg);
        let icon = icon.and_then(|icon| match icon.to_static() {
            IconKind::Svg(art) => Some(art),
            IconKind::Glyph(_) => None,
        });
        let search_choices =
            SearchChoices::build([def.controls.as_slice()], &def.searchable, &HashMap::new());
        let text_areas = TextAreas::build([def.controls.as_slice()], &text_values);

        Self {
            def,
            owner_plugin_id: None,
            visible: false,
            text_values,
            bool_values,
            choice_values,
            multi_choice_values,
            color_values,
            file_values,
            table_values,
            host_tables: HashMap::new(),
            cell_errors: Vec::new(),
            kpis: Vec::new(),
            collapsed_sections,
            disabled_controls,
            row_colors,
            list_trees,
            hidden_controls: HashSet::new(),
            dynamic_choice_options: HashMap::new(),
            search_choices,
            host_pickers: HostPickers::default(),
            text_areas,
            typing: Typing::default(),
            table_sorts: TableSorts::default(),
            sketches: Sketches::default(),
            marks,
            svg_handles,
            icon,
            open_calendar: None,
        }
    }

    pub fn is_listbox_multi(&self, control_id: &str) -> bool {
        is_listbox_multi_select(&self.def.controls, control_id)
    }

    pub fn choice_option_text(&self, control_id: &str, idx: usize) -> String {
        if let Some(opts) = self.dynamic_choice_options.get(control_id) {
            return opts.get(idx).cloned().unwrap_or_default();
        }
        find_choice_option_in_controls(&self.def.controls, control_id, idx).unwrap_or_default()
    }

    pub fn update_values(&mut self, mut values: HashMap<String, DialogValue>) {
        // A "title" value renames the panel, unless a control owns that id.
        if !declares_control_id(&self.def.controls, "title") {
            if let Some(DialogValue::Text(title)) = values.remove("title") {
                self.def.title = title;
            }
        }
        self.sketches.take_updates(&mut values);
        self.marks.take_updates(&mut values);
        self.typing.replaced_by(&values);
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
        self.text_areas.sync(&self.text_values);
        self.search_choices.refresh(
            [self.def.controls.as_slice()],
            &self.def.searchable,
            &self.dynamic_choice_options,
        );
    }

    /// Capture the complete current form state without changing the panel or document.
    ///
    /// Raw input is retained alongside typed values so partially-entered numbers are
    /// never replaced by a default or a lossy parse. Any validation error makes the
    /// snapshot unsuitable for submission; the plugin-facing submit path must reject it.
    pub fn snapshot(&self, tab_id: u64) -> PanelSnapshot {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum SnapshotValueKind {
            Text,
            Number,
            Bool,
            Choice,
            MultiChoice,
            Color,
            FilePath,
            Table,
        }

        /// Per-snapshot counters threaded through the recursive form walk.
        #[derive(Default)]
        struct SnapshotBudget {
            /// Current `Fields`/`Row`/`Column` nesting depth.
            depth: usize,
            /// Total table cells copied into this snapshot so far.
            cells: usize,
        }

        /// Length-cap one string value for the snapshot (the panel state
        /// keeps the real value; the copy in the snapshot is truncated and
        /// honestly reported).
        fn capped_text(raw: &str, id: &str, errors: &mut Vec<String>) -> String {
            if raw.chars().count() <= MAX_SNAPSHOT_VALUE_LEN {
                raw.to_string()
            } else {
                errors.push(format!(
                    "value for control id '{id}' exceeds the snapshot length budget; truncated"
                ));
                raw.chars().take(MAX_SNAPSHOT_VALUE_LEN).collect()
            }
        }

        fn declare_control(
            id: &str,
            value_kind: Option<SnapshotValueKind>,
            ids: &mut HashSet<String>,
            expected: &mut HashMap<String, SnapshotValueKind>,
            errors: &mut Vec<String>,
        ) {
            if id.trim().is_empty() {
                errors.push("control has a missing id".to_string());
            }
            if !ids.insert(id.to_string()) {
                errors.push(format!("duplicate control id '{id}'"));
            }
            if let Some(kind) = value_kind {
                expected.entry(id.to_string()).or_insert(kind);
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn snapshot_controls(
            state: &PluginPanelState,
            controls: &[DialogControl],
            values: &mut HashMap<String, DialogValue>,
            raw_text: &mut HashMap<String, String>,
            ids: &mut HashSet<String>,
            expected: &mut HashMap<String, SnapshotValueKind>,
            field_ids: &mut HashSet<String>,
            errors: &mut Vec<String>,
            budget: &mut SnapshotBudget,
        ) {
            for control in controls {
                match control {
                    DialogControl::InfoText { .. } | DialogControl::StyledText { .. } => {}
                    // An image is display, not a form value.
                    DialogControl::Svg { id, .. } | DialogControl::ImageButton { id, .. } => {
                        declare_control(id, None, ids, expected, errors);
                    }
                    // A label's text may be rewritten through `text_values`;
                    // it is display, not a form value.
                    DialogControl::Label { id, .. } => {
                        declare_control(id, Some(SnapshotValueKind::Text), ids, expected, errors);
                    }
                    DialogControl::Button { id, .. } | DialogControl::StyledButton { id, .. } => {
                        declare_control(id, None, ids, expected, errors);
                    }
                    // A host-paged table is display state the host serves;
                    // it is no form value of the plugin's.
                    DialogControl::HostPagedTable { id, .. }
                    | DialogControl::Sketch { id, .. }
                    | DialogControl::Map { id, .. } => {
                        declare_control(id, None, ids, expected, errors);
                    }
                    DialogControl::Text { id, .. }
                    | DialogControl::Password { id, .. }
                    | DialogControl::Date { id, .. } => {
                        declare_control(id, Some(SnapshotValueKind::Text), ids, expected, errors);
                        if let Some(raw) = state.text_values.get(id) {
                            raw_text.insert(id.clone(), capped_text(raw, id, errors));
                            values.insert(id.clone(), DialogValue::Text(raw.clone()));
                        } else {
                            errors.push(format!("missing text value for control id '{id}'"));
                        }
                    }
                    DialogControl::Number { id, .. } | DialogControl::Slider { id, .. } => {
                        declare_control(id, Some(SnapshotValueKind::Number), ids, expected, errors);
                        if let Some(raw) = state.text_values.get(id) {
                            raw_text.insert(id.clone(), capped_text(raw, id, errors));
                            match crate::ui::window::plugin_dialog::plugin_number(raw) {
                                Some(number) => {
                                    values.insert(id.clone(), DialogValue::Number(number));
                                }
                                _ => errors.push(format!(
                                    "invalid finite number for control id '{id}': '{raw}'"
                                )),
                            }
                        } else {
                            errors.push(format!("missing number value for control id '{id}'"));
                        }
                    }
                    DialogControl::Checkbox { id, .. } => {
                        declare_control(id, Some(SnapshotValueKind::Bool), ids, expected, errors);
                        if let Some(value) = state.bool_values.get(id) {
                            values.insert(id.clone(), DialogValue::Bool(*value));
                        } else {
                            errors.push(format!("missing checkbox value for control id '{id}'"));
                        }
                    }
                    DialogControl::ListRow { id, mark, .. } => {
                        let kind = mark.map(|_| SnapshotValueKind::Bool);
                        declare_control(id, kind, ids, expected, errors);
                        if mark.is_some() {
                            if let Some(value) = state.bool_values.get(id) {
                                values.insert(id.clone(), DialogValue::Bool(*value));
                            } else {
                                errors.push(format!("missing mark value for control id '{id}'"));
                            }
                        }
                    }
                    DialogControl::Choice { id, options, .. }
                    | DialogControl::RadioGroup { id, options, .. } => {
                        declare_control(id, Some(SnapshotValueKind::Choice), ids, expected, errors);
                        // Options replaced at run time are the ones shown.
                        let options = state.dynamic_choice_options.get(id).unwrap_or(options);
                        if let Some(index) = state.choice_values.get(id).copied() {
                            if let Some(text) = options.get(index) {
                                values.insert(
                                    id.clone(),
                                    DialogValue::Choice {
                                        index,
                                        text: text.clone(),
                                    },
                                );
                            } else {
                                errors.push(format!(
                                    "invalid choice index {index} for control id '{id}' with {} options",
                                    options.len()
                                ));
                            }
                        } else {
                            errors.push(format!("missing choice value for control id '{id}'"));
                        }
                    }
                    DialogControl::ListBox {
                        id,
                        options,
                        multi_select,
                        ..
                    } => {
                        let options = state.dynamic_choice_options.get(id).unwrap_or(options);
                        if *multi_select {
                            declare_control(
                                id,
                                Some(SnapshotValueKind::MultiChoice),
                                ids,
                                expected,
                                errors,
                            );
                            if let Some(indices) = state.multi_choice_values.get(id) {
                                let texts = indices
                                    .iter()
                                    .filter_map(|&i| options.get(i).cloned())
                                    .collect();
                                values.insert(
                                    id.clone(),
                                    DialogValue::MultiChoice {
                                        indices: indices.clone(),
                                        texts,
                                    },
                                );
                            } else {
                                errors.push(format!("missing listbox selection for control id '{id}'"));
                            }
                        } else {
                            declare_control(
                                id,
                                Some(SnapshotValueKind::Choice),
                                ids,
                                expected,
                                errors,
                            );
                            if let Some(index) = state.choice_values.get(id).copied() {
                                if let Some(text) = options.get(index) {
                                    values.insert(
                                        id.clone(),
                                        DialogValue::Choice {
                                            index,
                                            text: text.clone(),
                                        },
                                    );
                                } else if !options.is_empty() {
                                    errors.push(format!(
                                        "invalid choice index {index} for control id '{id}' with {} options",
                                        options.len()
                                    ));
                                }
                            } else {
                                errors.push(format!("missing listbox value for control id '{id}'"));
                            }
                        }
                    }
                    // A host picker's name and a drawing colour (api v61)
                    // are kept as text.
                    DialogControl::HostPicker { id, .. } | DialogControl::TextArea { id, .. } => {
                        declare_control(id, Some(SnapshotValueKind::Text), ids, expected, errors);
                        if let Some(name) = state.text_values.get(id) {
                            values.insert(id.clone(), DialogValue::Text(name.clone()));
                        } else {
                            errors.push(format!("missing name value for control id '{id}'"));
                        }
                    }
                    DialogControl::CadColorPicker { id, .. } => {
                        declare_control(id, Some(SnapshotValueKind::Text), ids, expected, errors);
                        match state.text_values.get(id).map(|text| text.parse()) {
                            Some(Ok(color)) => {
                                values.insert(id.clone(), DialogValue::CadColor(color));
                            }
                            _ => errors.push(format!("missing colour value for control id '{id}'")),
                        }
                    }
                    DialogControl::Color { id, .. } => {
                        declare_control(id, Some(SnapshotValueKind::Color), ids, expected, errors);
                        if let Some(value) = state.color_values.get(id) {
                            values.insert(id.clone(), DialogValue::Color(*value));
                        } else {
                            errors.push(format!("missing color value for control id '{id}'"));
                        }
                    }
                    DialogControl::FilePicker { id, .. }
                    | DialogControl::FolderPicker { id, .. } => {
                        declare_control(
                            id,
                            Some(SnapshotValueKind::FilePath),
                            ids,
                            expected,
                            errors,
                        );
                        if let Some(raw) = state.file_values.get(id) {
                            raw_text.insert(id.clone(), capped_text(raw, id, errors));
                            values.insert(id.clone(), DialogValue::FilePath(raw.clone()));
                        } else {
                            errors.push(format!("missing file value for control id '{id}'"));
                        }
                    }
                    DialogControl::Fields { id, controls, .. } => {
                        declare_control(id, None, ids, expected, errors);
                        field_ids.insert(id.clone());
                        if budget.depth >= MAX_SNAPSHOT_FIELDS_DEPTH {
                            errors.push(format!(
                                "fields '{id}' exceed the snapshot depth budget; skipped"
                            ));
                        } else {
                            budget.depth += 1;
                            let mut field_values = HashMap::new();
                            snapshot_controls(
                                state,
                                controls,
                                &mut field_values,
                                raw_text,
                                ids,
                                expected,
                                field_ids,
                                errors,
                                budget,
                            );
                            budget.depth -= 1;
                            values.insert(id.clone(), DialogValue::Fields(field_values));
                        }
                    }
                    DialogControl::Table { id, .. } | DialogControl::TypedTable { id, .. } => {
                        declare_control(id, Some(SnapshotValueKind::Table), ids, expected, errors);
                        if let Some(rows) = state.table_values.get(id) {
                            let total: usize = rows.iter().map(|row| row.len()).sum();
                            let over_rows = rows.len() > MAX_SNAPSHOT_TABLE_ROWS;
                            let over_cells = budget.cells + total > MAX_SNAPSHOT_TABLE_CELLS;
                            if !over_rows && !over_cells {
                                budget.cells += total;
                                values.insert(id.clone(), DialogValue::Table(rows.clone()));
                            } else {
                                // Keep whole rows until one of the caps
                                // lands; the plugin sees which rows exist
                                // via the error entry.
                                let mut kept_rows = Vec::new();
                                let mut kept_cells = 0usize;
                                for row in rows {
                                    if kept_rows.len() >= MAX_SNAPSHOT_TABLE_ROWS
                                        || budget.cells + kept_cells + row.len()
                                            > MAX_SNAPSHOT_TABLE_CELLS
                                    {
                                        break;
                                    }
                                    kept_cells += row.len();
                                    kept_rows.push(row.clone());
                                }
                                budget.cells += kept_cells;
                                errors.push(format!(
                                    "table '{id}' exceeds the snapshot budget ({} rows, {total} \
                                     cells); kept {} rows",
                                    rows.len(),
                                    kept_rows.len()
                                ));
                                values.insert(id.clone(), DialogValue::Table(kept_rows));
                            }
                        } else {
                            errors.push(format!("missing table value for control id '{id}'"));
                        }
                    }
                    DialogControl::Row { controls, .. }
                    | DialogControl::Column { controls, .. }
                    | DialogControl::Sized { controls, .. }
                    | DialogControl::Scroll { controls, .. }
                    | DialogControl::Tabs {
                        pages: controls, ..
                    }
                    | DialogControl::Popup { controls, .. } => {
                        // A tab strip's value is its selected tab.
                        if let DialogControl::Tabs { id, labels, .. } = control {
                            declare_control(
                                id,
                                Some(SnapshotValueKind::Choice),
                                ids,
                                expected,
                                errors,
                            );
                            let index = state.choice_values.get(id).copied().unwrap_or(0);
                            if let Some(text) = labels.get(index) {
                                let text = text.clone();
                                values.insert(id.clone(), DialogValue::Choice { index, text });
                            }
                        }
                        // A popup's value is whether it is open.
                        if let DialogControl::Popup { id, .. } = control {
                            declare_control(id, Some(SnapshotValueKind::Bool), ids, expected, errors);
                            let open = state.bool_values.get(id).copied().unwrap_or(false);
                            values.insert(id.clone(), DialogValue::Bool(open));
                        }
                        if budget.depth >= MAX_SNAPSHOT_FIELDS_DEPTH {
                            errors.push(
                                "controls exceed the snapshot depth budget; skipped".to_string(),
                            );
                        } else {
                            budget.depth += 1;
                            snapshot_controls(
                                state, controls, values, raw_text, ids, expected, field_ids,
                                errors, budget,
                            );
                            budget.depth -= 1;
                        }
                    }
                }
            }
        }

        fn validate_state_ids<'a>(
            state_ids: impl IntoIterator<Item = &'a String>,
            state_name: &str,
            allowed: &[SnapshotValueKind],
            ids: &HashSet<String>,
            expected: &HashMap<String, SnapshotValueKind>,
            errors: &mut Vec<String>,
        ) {
            for id in state_ids {
                match expected.get(id) {
                    Some(kind) if allowed.contains(kind) => {}
                    Some(_) => errors.push(format!(
                        "invalid {state_name} state type for control id '{id}'"
                    )),
                    None if ids.contains(id) => errors.push(format!(
                        "invalid {state_name} state type for control id '{id}'"
                    )),
                    None => errors.push(format!("unknown or stale {state_name} state id '{id}'")),
                }
            }
        }

        let mut values = HashMap::new();
        let mut raw_text = HashMap::new();
        let mut ids = HashSet::new();
        let mut expected = HashMap::new();
        let mut field_ids = HashSet::new();
        let mut errors = Vec::new();
        let mut budget = SnapshotBudget::default();

        snapshot_controls(
            self,
            &self.def.controls,
            &mut values,
            &mut raw_text,
            &mut ids,
            &mut expected,
            &mut field_ids,
            &mut errors,
            &mut budget,
        );

        validate_state_ids(
            self.text_values.keys(),
            "text_values",
            &[SnapshotValueKind::Text, SnapshotValueKind::Number],
            &ids,
            &expected,
            &mut errors,
        );
        validate_state_ids(
            self.bool_values.keys(),
            "bool_values",
            &[SnapshotValueKind::Bool],
            &ids,
            &expected,
            &mut errors,
        );
        validate_state_ids(
            self.choice_values.keys(),
            "choice_values",
            &[SnapshotValueKind::Choice],
            &ids,
            &expected,
            &mut errors,
        );
        validate_state_ids(
            self.multi_choice_values.keys(),
            "multi_choice_values",
            &[SnapshotValueKind::MultiChoice],
            &ids,
            &expected,
            &mut errors,
        );
        validate_state_ids(
            self.color_values.keys(),
            "color_values",
            &[SnapshotValueKind::Color],
            &ids,
            &expected,
            &mut errors,
        );
        validate_state_ids(
            self.file_values.keys(),
            "file_values",
            &[SnapshotValueKind::FilePath],
            &ids,
            &expected,
            &mut errors,
        );
        validate_state_ids(
            self.table_values.keys(),
            "table_values",
            &[SnapshotValueKind::Table],
            &ids,
            &expected,
            &mut errors,
        );
        for id in &self.collapsed_sections {
            if !field_ids.contains(id) {
                if ids.contains(id) {
                    errors.push(format!(
                        "invalid collapsed_sections state type for control id '{id}'"
                    ));
                } else {
                    errors.push(format!(
                        "unknown or stale collapsed_sections state id '{id}'"
                    ));
                }
            }
        }

        errors.sort_unstable();
        errors.dedup();

        PanelSnapshot {
            panel_id: self.def.id.clone(),
            plugin_id: self.owner_plugin_id.clone().unwrap_or_default(),
            tab_id,
            values,
            raw_text,
            errors,
        }
    }

    pub fn view<'a>(&'a self, num_id: u32, width: f32, chrome: Chrome) -> Element<'a, Message> {
        let tbar = title_bar(PanelId::Plugin(num_id), self.def.title.clone(), chrome);

        if self.def.style == PanelStyle::Form {
            const FORM_SPACING: f32 = 8.0;
            const FORM_BODY_PAD: [u16; 2] = [8, 10];
            let form_view = FormControlView {
                panel_id: Some(&self.def.id),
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
                panel_def: Some(&self.def),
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
                maps: None,
                marks: &self.marks,
                submits: &[],
                steps: &self.def.steps,
                pointer: &self.def.pointer,
                svg_handles: &self.svg_handles,
                open_calendar: &self.open_calendar,
                host_tables: Some(&self.host_tables),
            };
            return self.palette_view(tbar, width, FORM_SPACING, FORM_BODY_PAD.into(), move |control| {
                form_view.view_control_inner(control, false)
            });
        }

        self.palette_view(tbar, width, km::TOOL_GAP, Padding::ZERO.top(km::TOOL_GAP), |control| {
            self.in_stack(&self.def.controls, control, self.view_control_inner(control, false))
        })
    }

    /// The panel's body in a scroll area, its filling lists as tall as the
    /// height left, and the footer under it.
    fn palette_view<'a>(
        &'a self,
        title_bar: Element<'a, Message>,
        width: f32,
        spacing: f32,
        padding: Padding,
        view: impl Fn(&'a DialogControl) -> Element<'a, Message> + 'a,
    ) -> Element<'a, Message> {
        let shown = |controls: &'a [DialogControl]| {
            controls.iter().filter(|c| !c.id().is_some_and(|id| self.hidden_controls.contains(id)))
        };
        let (body, footer) = self.def.controls.split_at(self.def.body().len());
        let footer = (shown(footer).count() > 0).then(|| {
            let controls = stacked(footer, &self.hidden_controls, spacing, &view).width(Fill);
            container(container(controls).padding(padding)).padding(Padding {
                left: km::GRID_INSET_L,
                right: km::GRID_INSET_R,
                bottom: km::TOOL_GAP,
                ..Padding::ZERO
            })
        });
        let fields = !self.cell_errors.is_empty() || !self.kpis.is_empty();
        let items = move || {
            let fields = fields.then(|| (host_edit_fields_view(&self.cell_errors, &self.kpis), None));
            let least = |c: &DialogControl| c.id().and_then(|id| self.def.fill_height(id));
            let views = grouped(body, &self.hidden_controls, &view).into_iter();
            views.map(|(c, view)| (view, least(c))).chain(fields).collect::<Vec<_>>()
        };
        let fills = shown(body).any(|c| c.id().is_some_and(|id| self.def.fill_height(id).is_some()));
        let area: Element<'a, Message> = if fills {
            iced::widget::responsive(move |size| {
                let height = size.height - padding.top - padding.bottom;
                let column = fill_column::FillColumn::new(items(), height, spacing);
                kit::scroll_area(container(column).padding(padding).width(Fill))
            })
            .into()
        } else if let Some(area) = self.page_under_its_tabs() {
            area
        } else {
            let col = items().into_iter().fold(column![].spacing(spacing).width(Fill), |col, (item, _)| col.push(item));
            kit::scroll_area(container(col).padding(padding).width(Fill))
        };
        kit::palette(title_bar, column![area].push(footer).height(Fill), width)
    }

    /// A value control as a row of the Properties grid: its label in the
    /// name cell, the field, list, check box, swatch or path in the value
    /// cell. Anything else is laid out by [`Self::view_control_inner`].
    fn view_field_item_bare<'a>(
        &'a self,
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
        let panel_id = self.def.id.clone();
        match control {
            DialogControl::Date {
                id, label, format, ..
            } => {
                use crate::ui::window::date_field::{calendar_button, with_calendar};
                let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let pid = panel_id.clone();
                let cid = id.clone();
                let input = grid_field(current, self.hint(id), is_disabled, self.marks.is_invalid(id), submit(&panel_id, id), move |val| {
                    Message::PluginPanel(PluginPanelMsg::TextChange(pid.clone(), cid.clone(), val))
                });
                let shown = self
                    .open_calendar
                    .as_ref()
                    .filter(|(open, _, _)| open == id)
                    .map(|(_, year, month)| (*year, *month));
                let pid = panel_id.clone();
                let cid = id.clone();
                let on_date = move |msg| Message::PluginPanel(PluginPanelMsg::Date(pid.clone(), cid.clone(), msg));
                let field = row![input, calendar_button(is_disabled, &on_date)]
                    .align_y(iced::Alignment::Center)
                    .into();
                grid_row(label, with_calendar(field, format, current, shown, on_date))
            }
            DialogControl::Text { id, label, .. } | DialogControl::Number { id, label, .. } => {
                let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let pid = panel_id.clone();
                let cid = id.clone();
                let steps = self.def.steps.get(id).map_or(&[][..], Vec::as_slice);
                field_row(label, current, self.hint(id), is_disabled, self.marks.is_invalid(id), false, steps, submit(&panel_id, id), move |val| {
                    Message::PluginPanel(PluginPanelMsg::TextChange(pid.clone(), cid.clone(), val))
                })
            }
            DialogControl::Password { id, label, .. } => {
                let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let pid = panel_id.clone();
                let cid = id.clone();
                field_row(label, current, self.hint(id), is_disabled, self.marks.is_invalid(id), true, &[], submit(&panel_id, id), move |val| {
                    Message::PluginPanel(PluginPanelMsg::TextChange(pid.clone(), cid.clone(), val))
                })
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
                let pid = panel_id.clone();
                let cid = id.clone();
                let mut sl = slider(lo..=hi, val, move |v| {
                    if is_disabled {
                        Message::Noop
                    } else {
                        Message::PluginPanel(PluginPanelMsg::SliderChange(pid.clone(), cid.clone(), v))
                    }
                })
                .width(Fill);
                if let Some(st) = step.filter(|s| s.is_finite() && *s > 0.0) {
                    sl = sl.step(st);
                }
                grid_row(
                    label,
                    value_box(
                        row![sl, kit::value_text(format_slider_value(val), false)]
                            .spacing(km::TOOL_GAP)
                            .align_y(iced::Alignment::Center),
                    ),
                )
            }
            DialogControl::Checkbox { id, label, .. } => {
                let current = self.bool_values.get(id).copied().unwrap_or(false);
                let pid = panel_id.clone();
                let cid = id.clone();
                let mut cb = checkbox(current).size(km::CHECK);
                if !is_disabled {
                    cb = cb.on_toggle(move |checked| {
                        Message::PluginPanel(PluginPanelMsg::BoolToggle(pid.clone(), cid.clone(), checked))
                    });
                }
                grid_row(label, value_box(cb))
            }
            DialogControl::Choice {
                id, label, options, ..
            } => {
                if let Some(search) = self.palette_search_choice(id, label, is_disabled) {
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
                let pid = panel_id.clone();
                let cid = id.clone();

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
            DialogControl::Color { id, label, .. } => {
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
            DialogControl::FilePicker { id, label, .. }
            | DialogControl::FolderPicker { id, label, .. } => {
                let current = self.file_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let pid = panel_id.clone();
                let cid = id.clone();
                let cid_for_pick = id.clone();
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
            _ => self.view_control_bare(control, parent_disabled),
        }
    }

    fn view_control_bare<'a>(
        &'a self,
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
        let panel_id = self.def.id.clone();
        match control {
            DialogControl::Tabs {
                id,
                labels,
                pages,
                default_index,
            } => self.palette_tabs(id, labels, pages, *default_index, is_disabled),
            DialogControl::Popup {
                id,
                controls,
                width,
            } => self.palette_popup(id, controls, *width, is_disabled),
            DialogControl::ListRow { id, .. } => list_row(
                Some(&self.def.id),
                control,
                self.bool_values.get(id).copied().unwrap_or(false),
                self.def.tooltips.contains_key(id),
                is_disabled,
            ),
            DialogControl::HostPicker {
                id,
                label,
                table,
                default,
            } => self.palette_host_picker(id, label, *table, default, is_disabled),
            DialogControl::CadColorPicker { id, label, default } => {
                self.palette_cad_color(id, label, *default, is_disabled)
            }
            DialogControl::TextArea {
                id, label, lines, ..
            } => self.palette_text_area(id, label, *lines, is_disabled),
            DialogControl::Map { .. } => only_in_a_dialog(),
            DialogControl::Sketch {
                id,
                width,
                height,
                items,
            } => {
                let picture = sketch_view(self.sketches.get(id).unwrap_or(items), *width, *height);
                let on = self.def.pointer.get(id).copied().filter(|_| !is_disabled);
                container(preview(
                    Some(&self.def.id),
                    id,
                    on,
                    picture,
                    Units::Marks(*width),
                ))
                .padding([4.0, km::CELL_PAD_X])
                .into()
            }
            DialogControl::InfoText { text: msg, align_h }
            | DialogControl::Label {
                text: msg, align_h, ..
            } => {
                let display_msg = control
                    .id()
                    .and_then(|id| self.text_values.get(id))
                    .map_or(msg.as_str(), String::as_str);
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
            DialogControl::StyledText {
                text: msg,
                style,
                align_h,
            } => {
                let shown = if *style == TextStyle::Heading {
                    text(msg).size(ui_text::UI_TITLE).line_height(ui_text::large_line())
                } else {
                    text(msg).size(ui_text::UI).line_height(ui_text::line())
                };
                styled_text(shown, *style, *align_h)
            }
            DialogControl::Svg { id, height, .. } => {
                let image = self.svg_handles.get(id);
                let picture = svg_image(image, *height);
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
            DialogControl::ImageButton {
                id,
                label,
                height,
                action,
                ..
            } => {
                let pid = panel_id.clone();
                let cid = id.clone();
                let act = action.clone();
                let img = svg_image(self.svg_handles.get(id), Some(height.unwrap_or(km::TOOL_H)));
                let content: Element<'a, Message> = if let Some(lbl) =
                    label.as_deref().filter(|s| !s.is_empty())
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
                    let pid = panel_id.clone();
                    let cid = id.clone();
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
                let group: Element<'a, Message> = if *horizontal {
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
                let mut list_col = column![].width(Fill);
                let owner = self.def.id.as_str();
                let by_row = self.marks.tips_by_row(id);
                for (idx, opt) in effective_options.iter().enumerate() {
                    let is_selected = if *multi_select {
                        multi_sel.is_some_and(|v| v.contains(&idx))
                    } else {
                        single_idx == Some(idx)
                    };
                    let pid = panel_id.clone();
                    let cid = id.clone();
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
            DialogControl::Row {
                controls,
                align_h,
                align_v,
            } => {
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
            DialogControl::Sized { controls, width } => {
                stacked(controls, &self.hidden_controls, km::TOOL_GAP, |c| {
                    self.in_stack(controls, c, self.view_control_inner(c, is_disabled))
                })
                .width(sized_width(*width))
                .into()
            }
            DialogControl::Scroll { controls, max_height } => scrolled(
                stacked(controls, &self.hidden_controls, km::TOOL_GAP, |c| {
                    self.in_stack(controls, c, self.view_control_inner(c, is_disabled))
                }),
                *max_height,
            ),
            DialogControl::Column {
                controls,
                align_h,
                align_v,
            } => {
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
                // A styled button (API v36) in the primary style takes the
                // palette's accent, as its primary tool buttons do.
                let primary = matches!(
                    control,
                    DialogControl::StyledButton {
                        style: ButtonStyle::Primary,
                        ..
                    }
                );
                let pid = panel_id.clone();
                let cid = id.clone();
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
                    btn = btn.width(Length::Fixed(*w));
                } else {
                    btn = btn.width(Fill);
                }
                btn.into()
            }
            DialogControl::Text { .. }
            | DialogControl::Password { .. }
            | DialogControl::Number { .. }
            | DialogControl::Slider { .. }
            | DialogControl::Checkbox { .. }
            | DialogControl::Choice { .. }
            | DialogControl::Color { .. }
            | DialogControl::FilePicker { .. }
            | DialogControl::FolderPicker { .. }
            | DialogControl::Date { .. } => self.view_field_item_bare(control, parent_disabled),
            DialogControl::Fields {
                id,
                title,
                controls,
                ..
            } => {
                let mut group_col = column![].width(Fill);
                let is_collapsed = self.collapsed_sections.contains(id);
                if let Some(t) = title {
                    group_col = group_col.push(kit::category_bar(
                        t.clone(),
                        is_collapsed,
                        Message::PluginPanel(PluginPanelMsg::SectionToggle(panel_id.clone(), id.clone())),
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
                let sort = self.table_sorts.get(id);
                let widths = self.def.column_widths.get(id);
                let can_sort = self.def.sortable_tables.iter().any(|t| t == id);
                let mut table_col = column![].spacing(km::TOOL_GAP).width(Fill);

                if let Some(lbl) = label {
                    table_col = table_col.push(
                        text(lbl)
                            .size(ui_text::UI)
                            .line_height(ui_text::line())
                            .font(kit::SEMIBOLD),
                    );
                }

                // Table headers, as the kit's column header: surface_raised,
                // semibold titles, 1 px palette-body lines between them.
                let mut header_row = row![]
                    .spacing(km::line())
                    .align_y(iced::Alignment::Center)
                    .width(Fill);
                for (c_idx, h) in headers.iter().enumerate() {
                    let title = text(h)
                        .size(ui_text::UI)
                        .line_height(ui_text::line())
                        .font(kit::SEMIBOLD)
                        .wrapping(iced::widget::text::Wrapping::None);
                    let header = container(header_title(title.into(), sort, c_idx))
                        .padding([0.0, km::CELL_PAD_X])
                        .height(Length::Fixed(km::ROW_H))
                        .align_y(iced::Alignment::Center)
                        .width(column_width(widths, c_idx))
                        .clip(true)
                        .style(|theme: &Theme| container::Style {
                            background: Some(iced::Background::Color(chrome::surface_raised(
                                theme,
                            ))),
                            ..Default::default()
                        });
                    let on_sort =
                        can_sort.then(|| sort_message(Some(panel_id.as_str()), id, c_idx));
                    header_row = header_row.push(crate::ui::kit::tooltip(
                        sortable(header.into(), on_sort),
                        h.as_str(),
                        crate::ui::kit::TipPosition::Bottom,
                    ));
                }
                if *allow_delete {
                    header_row = header_row.push(
                        container(Space::new().width(km::BAR_BUTTON).height(km::ROW_H)).style(
                            |theme: &Theme| container::Style {
                                background: Some(iced::Background::Color(chrome::surface_raised(
                                    theme,
                                ))),
                                ..Default::default()
                            },
                        ),
                    );
                }

                // Table data rows: plain text until hovered or typed in,
                // 1 px lines between rows and cells.
                let current_rows = self.table_values.get(id);
                let mut rows_list = column![header_row].spacing(km::line()).width(Fill);

                if let Some(rows) = current_rows {
                    for r_idx in display_order(rows, sort) {
                        let row_cells = &rows[r_idx];
                        let mut r_widget = row![]
                            .spacing(km::line())
                            .align_y(iced::Alignment::Center)
                            .width(Fill);
                        for (c_idx, cell_text) in row_cells.iter().enumerate() {
                            let pid = panel_id.clone();
                            let tid = id.clone();
                            let mut ti = text_input("", cell_text.as_str())
                                .style(cell_field_style)
                                .padding(kit::FIELD_PAD)
                                .size(ui_text::UI)
                                .line_height(ui_text::line())
                                .width(Fill);
                            let change = move |val| {
                                Message::PluginPanel(PluginPanelMsg::TableCellChange(
                                    pid.clone(),
                                    tid.clone(),
                                    r_idx,
                                    c_idx,
                                    val,
                                ))
                            };
                            if !is_disabled {
                                ti = ti.on_input(change.clone()).on_submit(enter_stays());
                            }
                            let cell = typed_table_cell(
                                kinds.get(c_idx),
                                cell_text,
                                kit::undoing(ti, cell_text, (!is_disabled).then(|| change.clone())),
                                is_disabled,
                                ui_text::UI,
                                change,
                                Message::PluginPanel(PluginPanelMsg::TableFillColumn(
                                    panel_id.clone(),
                                    id.clone(),
                                    r_idx,
                                    c_idx,
                                )),
                            );
                            r_widget = r_widget.push(body_cell(cell, column_width(widths, c_idx)));
                        }
                        if *allow_delete {
                            let pid = panel_id.clone();
                            let tid = id.clone();
                            let del_btn = button(
                                container(crate::ui::icons::tinted(
                                    crate::ui::icons::CLOSE,
                                    km::BAR_ICON,
                                    chrome::text,
                                ))
                                .center(Fill),
                            )
                            .on_press_maybe(
                                (!is_disabled)
                                    .then(|| Message::PluginPanel(PluginPanelMsg::TableRemoveRow(pid, tid, r_idx))),
                            )
                            .width(Length::Fixed(km::BAR_BUTTON))
                            .height(Length::Fixed(km::ROW_H))
                            .padding(0)
                            .style(kit::flat_button_style(false));
                            r_widget = r_widget.push(body_cell(del_btn, Length::Shrink));
                        }
                        rows_list =
                            rows_list.push(mouse_area(r_widget).on_press(Message::PluginPanel(
                                PluginPanelMsg::TableRowClick(panel_id.clone(), id.clone(), r_idx),
                            )));
                    }
                }

                // A long table scrolls inside a bounded box: laid out at full
                // height, a 1000-row result table made every repaint allocate a
                // full-content buffer and ran the machine out of memory.
                let row_count = current_rows.map_or(0, |rows| rows.len());
                let grid_height = if row_count > TABLE_SHRINK_ROWS {
                    Length::Fixed(TABLE_MAX_HEIGHT_PX)
                } else {
                    Length::Shrink
                };
                let grid_container = container(
                    scrollable(rows_list)
                        .direction(scrollable::Direction::Vertical(
                            scrollable::Scrollbar::new()
                                .width(km::SCROLLBAR_W)
                                .scroller_width(km::SCROLL_THUMB_W),
                        ))
                        .style(kit::scroll_style)
                        .height(grid_height)
                        .width(Fill),
                )
                .padding(km::line())
                .style(|theme: &Theme| container::Style {
                    background: Some(iced::Background::Color(chrome::surface_raised(theme))),
                    ..Default::default()
                })
                .width(Fill);

                table_col = table_col.push(grid_container);

                if *allow_add {
                    let pid = panel_id.clone();
                    let tid = id.clone();
                    table_col = table_col.push(
                        row![
                            Space::new().width(Fill),
                            kit::text_button(
                                crate::t!("Add row").into_owned(),
                                (!is_disabled).then(|| Message::PluginPanel(PluginPanelMsg::TableAddRow(pid, tid))),
                                false,
                            )
                        ]
                        .width(Fill),
                    );
                }

                table_col.into()
            }
            DialogControl::HostPagedTable {
                id,
                label,
                columns,
                key_column,
                tree,
                ..
            } => host_paged_table_body(
                panel_id.as_str(),
                id,
                label.as_ref(),
                columns,
                key_column,
                *tree,
                self.host_tables.get(id),
            ),
        }
    }
}

// ── Kit mapping ──────────────────────────────────────────────────────────────

/// A control as a row of the Properties grid: `label` in the name cell,
/// `value` in the value cell. Without a label, `value` over the full width.
fn grid_row<'a>(label: &str, value: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    if label.is_empty() {
        return container(value).width(Fill).into();
    }
    kit::shrinking_row_view(kit::name_text(label.to_string()), value.into())
}

/// A text field as a [`grid_row`]. Without a label it stands alone (a search
/// field), so it is drawn as a box one toolbar row high.
fn field_row<'a>(
    label: &str,
    current: &'a str,
    hint: &str,
    disabled: bool,
    invalid: bool,
    secure: bool,
    steps: &'a [String],
    on_submit: Message,
    on_input: impl Fn(String) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let on_input = (!disabled).then_some(on_input);
    let field = panel_field(current, hint, invalid, on_submit, on_input.clone()).secure(secure);
    let stepped = |field| kit::stepped(field, current, steps, on_input.clone());
    if !label.is_empty() {
        return grid_row(label, kit::undoing(stepped(field), current, on_input));
    }
    let field = field
        .padding([(km::TOOL_H - ui_text::UI_LINE) / 2.0, km::CELL_PAD_X])
        .style(marked_input(box_field_style, invalid));
    container(kit::searching(stepped(field), current, on_input))
        .padding([FIELD_ROOM, 0.0])
        .width(Fill)
        .into()
}

/// What Enter in a table cell of a panel sends: nothing happens, and the key
/// does not go on to the command line, where it would repeat the last command.
fn enter_stays() -> Message {
    Message::Noop
}

/// The message Enter in the text field `id` of the panel `panel_id` sends.
pub(crate) fn submit(panel_id: &str, id: &str) -> Message {
    Message::PluginPanel(PluginPanelMsg::Submit(panel_id.to_string(), id.to_string()))
}

/// A text field filling a grid value cell, showing `hint` while empty;
/// Enter sends `on_submit`. Read-only, and muted, while `disabled`.
fn grid_field<'a>(
    current: &str,
    hint: &str,
    disabled: bool,
    invalid: bool,
    on_submit: Message,
    on_input: impl Fn(String) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let on_input = (!disabled).then_some(on_input);
    kit::undoing(panel_field(current, hint, invalid, on_submit, on_input.clone()), current, on_input)
}

fn panel_field<'a>(
    current: &str,
    hint: &str,
    invalid: bool,
    on_submit: Message,
    on_input: Option<impl Fn(String) -> Message + 'a>,
) -> text_input::TextInput<'a, Message> {
    let on_submit = on_input.as_ref().map(|_| on_submit);
    text_input(hint, current)
        .size(ui_text::UI)
        .line_height(ui_text::line())
        .padding(kit::FIELD_PAD)
        .style(marked_input(grid_field_style, invalid))
        .width(Fill)
        .on_input_maybe(on_input)
        .on_submit_maybe(on_submit)
}

/// A value cell's content inset like the grid's text.
fn value_box<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding([0.0, km::CELL_PAD_X])
        .height(Length::Fixed(km::ROW_H))
        .align_y(iced::Alignment::Center)
        .width(Fill)
        .into()
}

/// A table cell on the surface, one row high.
fn body_cell<'a>(content: impl Into<Element<'a, Message>>, width: Length) -> Element<'a, Message> {
    container(content)
        .height(Length::Fixed(km::ROW_H))
        .width(width)
        .style(|theme: &Theme| container::Style {
            background: Some(iced::Background::Color(chrome::surface(theme))),
            ..Default::default()
        })
        .into()
}

/// The empty projection a host-paged table renders from before its first
/// page is served: one shared, never-mutated default.
fn empty_host_table_view() -> &'static HostTableViewState {
    static EMPTY: std::sync::OnceLock<HostTableViewState> = std::sync::OnceLock::new();
    EMPTY.get_or_init(HostTableViewState::default)
}

/// What a value cell of a host-paged table shows: the text typed in the
/// cell while there is one, else the value the host served for it. A commit
/// reads the typed text only, so an untouched cell commits nothing.
fn cell_shown(drafts: &HashMap<String, String>, draft_key: &str, served: &str) -> String {
    drafts
        .get(draft_key)
        .cloned()
        .unwrap_or_else(|| served.to_owned())
}

/// A host-paged table (api v51, S08): the header row, the host-served rows
/// of the bounded window, and the fetch status. The host writes the
/// projection; this view only reads it. The key column renders as the row's
/// activation affordance (a double click activates the row); every other
/// cell is a field whose Enter commits — a directly bound column is written
/// by the host, another column reaches the panel's owner as a `table_edit`
/// action. A draft never commits by itself: leaving the cell drops it.
/// Shared by the palette-style panel view and the form-style renderer.
pub(crate) fn host_paged_table_body<'a>(
    panel_id: &str,
    id: &str,
    label: Option<&'a String>,
    columns: &'a [ocs_plugin_api::dialog::HostTableColumn],
    key_column: &str,
    tree: bool,
    state: Option<&'a HostTableViewState>,
) -> Element<'a, Message> {
    let state = state.unwrap_or_else(|| empty_host_table_view());
    let mut table_col = column![].spacing(km::TOOL_GAP).width(Fill);

    if let Some(lbl) = label {
        table_col = table_col.push(
            text(lbl)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .font(kit::SEMIBOLD),
        );
    }

    // Header row, like the static table tier's.
    let mut header_row = row![]
        .spacing(km::line())
        .align_y(iced::Alignment::Center)
        .width(Fill);
    if tree {
        header_row = header_row.push(container(Space::new().width(km::BAR_BUTTON)).height(km::ROW_H));
    }
    for column in columns {
        header_row = header_row.push(
            container(
                text(&column.label)
                    .size(ui_text::UI)
                    .line_height(ui_text::line())
                    .font(kit::SEMIBOLD)
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .padding([0.0, km::CELL_PAD_X])
            .height(Length::Fixed(km::ROW_H))
            .align_y(iced::Alignment::Center)
            .width(Fill)
            .clip(true)
            .style(|theme: &Theme| container::Style {
                background: Some(iced::Background::Color(chrome::surface_raised(theme))),
                ..Default::default()
            }),
        );
    }

    // The served rows: the key cell is the activation affordance, the
    // other cells are fields that commit on Enter.
    let mut rows_list = column![header_row].spacing(km::line()).width(Fill);
    for (r_idx, served) in state.rows.iter().enumerate() {
        let mut r_widget = row![]
            .spacing(km::line())
            .align_y(iced::Alignment::Center)
            .width(Fill);
        if tree {
            let pid = panel_id.to_string();
            let tid = id.to_string();
            let expanded = state.expanded.contains(&served.key);
            let affordance = if served.expandable || expanded {
                button(
                    container(text(if expanded { "▾" } else { "▸" }).size(ui_text::UI))
                        .center(Fill),
                )
                .on_press_maybe(served.expandable.then(|| {
                    Message::PluginPanel(PluginPanelMsg::HostTableExpand(
                        pid, tid, r_idx,
                    ))
                }))
                .width(Length::Fixed(km::BAR_BUTTON))
                .height(Length::Fixed(km::ROW_H))
                .padding(0)
                .style(kit::flat_button_style(false))
            } else {
                button(container(Space::new().width(Fill)))
                    .width(Length::Fixed(km::BAR_BUTTON))
                    .height(Length::Fixed(km::ROW_H))
                    .padding(0)
                    .style(kit::flat_button_style(false))
            };
            r_widget = r_widget.push(body_cell(affordance, Length::Shrink));
        }
        let indent = Padding {
            left: indent_value(served.depth),
            ..Padding::ZERO
        };
        for (c_idx, column) in columns.iter().enumerate() {
            let cell_text = served.cells.get(c_idx).map(String::as_str).unwrap_or("");
            let pid = panel_id.to_string();
            let tid = id.to_string();
            let cell: Element<'a, Message> = if column.id == key_column {
                button(
                    container(
                        text(cell_text)
                            .size(ui_text::UI)
                            .line_height(ui_text::line())
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .padding([0.0, km::CELL_PAD_X])
                    .center_y(Length::Fixed(km::ROW_H))
                    .width(Fill),
                )
                .on_press(Message::PluginPanel(PluginPanelMsg::HostTableRowClick(
                    pid, tid, r_idx,
                )))
                .width(Fill)
                .height(Length::Fixed(km::ROW_H))
                .padding(0)
                .style(kit::flat_button_style(false))
                .into()
            } else {
                let draft_key = format!("{r_idx}:{c_idx}");
                let draft = cell_shown(&state.drafts, &draft_key, cell_text);
                let (pid_input, tid_input) = (pid.clone(), tid.clone());
                let (pid_submit, tid_submit) = (pid, tid);
                let on_input = move |val| {
                    Message::PluginPanel(PluginPanelMsg::HostTableCellDraft(
                        pid_input.clone(),
                        tid_input.clone(),
                        r_idx,
                        c_idx,
                        val,
                    ))
                };
                let field = text_input("", draft.as_str())
                    .style(cell_field_style)
                    .padding(kit::FIELD_PAD)
                    .size(ui_text::UI)
                    .line_height(ui_text::line())
                    .width(Fill)
                    .on_input(on_input.clone())
                    .on_submit(Message::PluginPanel(PluginPanelMsg::HostTableCellCommit(
                        pid_submit, tid_submit, r_idx, c_idx,
                    )));
                kit::undoing(field, draft.as_str(), Some(on_input))
            };
            r_widget = r_widget.push(container(cell).padding(indent).width(Fill));
        }
        rows_list = rows_list.push(r_widget);
    }

    let row_count = state.rows.len();
    let grid_height = if row_count > TABLE_SHRINK_ROWS {
        Length::Fixed(TABLE_MAX_HEIGHT_PX)
    } else {
        Length::Shrink
    };
    let grid_container = container(
        scrollable(rows_list)
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new()
                    .width(km::SCROLLBAR_W)
                    .scroller_width(km::SCROLL_THUMB_W),
            ))
            .style(kit::scroll_style)
            .height(grid_height)
            .width(Fill),
    )
    .padding(km::line())
    .style(|theme: &Theme| container::Style {
        background: Some(iced::Background::Color(chrome::surface_raised(theme))),
        ..Default::default()
    })
    .width(Fill);

    table_col = table_col.push(grid_container);

    // The fetch status: what the last page fetch answered, the served
    // window against the true total, and the next page when one exists.
    if let Some(status) = &state.status {
        table_col = table_col.push(
            text(status)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .style(move |theme: &Theme| iced::widget::text::Style {
                    color: Some(chrome::muted(theme)),
                })
                .wrapping(iced::widget::text::Wrapping::Word),
        );
    }
    let total_suffix = state.total.map_or_else(String::new, |total| {
        format!(" of {total}")
    });
    if row_count > 0 || state.total.is_some() {
        table_col = table_col.push(
            text(format!("{row_count}{total_suffix} rows"))
                .size(ui_text::UI)
                .line_height(ui_text::line()),
        );
    }
    if !state.complete {
        let pid = panel_id.to_string();
        let tid = id.to_string();
        table_col = table_col.push(
            row![
                Space::new().width(Fill),
                kit::text_button(
                    crate::t!("Show more").into_owned(),
                    Some(Message::PluginPanel(PluginPanelMsg::HostTableFetchNext(
                        pid, tid
                    ))),
                    false,
                )
            ]
            .width(Fill),
        );
    }

    table_col.into()
}

fn indent_value(depth: u8) -> f32 {
    km::CELL_PAD_X * f32::from(depth) * 1.5
}

/// The direct-edit fields of api v51, under the table they belong to: the
/// field-level reasons of the op the last cell commit ran, then its
/// summary's key figures. Empty lists render nothing.
fn host_edit_fields_view<'a>(
    cell_errors: &'a [ocs_plugin_api::dialog::PanelCellError],
    kpis: &'a [ocs_plugin_api::dialog::PanelKpi],
) -> Element<'a, Message> {
    let mut col = column![].spacing(km::line()).width(Fill);
    for error in cell_errors {
        let where_text = if error.path.is_empty() {
            String::new()
        } else {
            format!("{}: ", error.path)
        };
        col = col.push(
            text(format!("{where_text}{} ({})", error.message, error.code))
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .style(|theme: &Theme| iced::widget::text::Style {
                    color: Some(chrome::danger(theme)),
                })
                .wrapping(iced::widget::text::Wrapping::Word),
        );
    }
    if !kpis.is_empty() {
        let figures = kpis
            .iter()
            .map(|kpi| format!("{}: {}", kpi.label, kpi.value))
            .collect::<Vec<_>>()
            .join("   ");
        col = col.push(
            text(figures)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .font(kit::SEMIBOLD)
                .wrapping(iced::widget::text::Wrapping::Word),
        );
    }
    col.into()
}

/// A grid field's style: [`kit::field_style`], its text muted while it
/// takes no input.
fn grid_field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = kit::field_style(theme, status);
    if matches!(status, text_input::Status::Disabled) {
        style.value = chrome::muted(theme);
    }
    style
}

/// The style of a field that stands alone: the kit's filled box, with an
/// edge that shows where to type on a light surface too.
fn box_field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = kit::combo_style(theme, status);
    if !matches!(status, text_input::Status::Focused { .. }) {
        style.border.color = chrome::border(theme);
    }
    if matches!(status, text_input::Status::Disabled) {
        style.value = chrome::muted(theme);
    }
    style
}

/// A table cell's field: plain text until hovered or typed in.
fn cell_field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = kit::field_style(theme, status);
    if matches!(
        status,
        text_input::Status::Active | text_input::Status::Disabled
    ) {
        style.background = iced::Background::Color(iced::Color::TRANSPARENT);
        style.border.color = iced::Color::TRANSPARENT;
    }
    style
}

fn is_blank_line(control: &DialogControl) -> bool {
    matches!(control, DialogControl::StyledText { text, .. } if text.trim().is_empty())
}

/// Whether a control in `controls`, at any depth, has id `id`.
fn declares_control_id(controls: &[DialogControl], id: &str) -> bool {
    controls.iter().any(|control| {
        control.id() == Some(id)
            || match control {
                DialogControl::Row { controls, .. }
                | DialogControl::Column { controls, .. }
                | DialogControl::Sized { controls, .. }
                | DialogControl::Scroll { controls, .. }
                | DialogControl::Fields { controls, .. }
                | DialogControl::Tabs {
                    pages: controls, ..
                }
                | DialogControl::Popup { controls, .. } => declares_control_id(controls, id),
                _ => false,
            }
    })
}


/// Plugin panels: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PluginPanelMsg {
    // ── Plugin dock panels ─────────────────────────────────────────────────
    ButtonClick(String, String, Option<String>),
    TextChange(String, String, String),
    /// Enter in a text field of a panel (API v94): panel, control.
    Submit(String, String),
    BoolToggle(String, String, bool),
    /// The triangle (`toggle`) or the button (`button`) of a list row (API
    /// v92): panel, row, action.
    RowPart(String, String, &'static str),
    /// A click or a drag in a preview (API v114): panel, control, action,
    /// points.
    Pointer(String, String, &'static str, Vec<[f32; 2]>),
    ChoiceSelect(String, String, usize, String),
    SliderChange(String, String, f64),
    ListSelect(String, String, usize),
    /// A right-click on a ListBox row (API v90): panel, control, row.
    ListRightClick(String, String, usize),
    /// A click on the triangle of a tree row of a ListBox (API v90).
    ListToggle(String, String, usize),
    FilePick(String, String),
    FilePicked(String, String, Option<std::path::PathBuf>),
    FileTextChange(String, String, String),
    /// The calendar of a date field in a plugin dock panel (API v33): panel,
    /// control.
    Date(String, String, crate::ui::window::date_field::DateMsg),
    TableCellChange(String, String, usize, usize, String),
    /// Copy a cell to its whole column from the context menu: panel, table, row, column.
    TableFillColumn(String, String, usize, usize),
    TableAddRow(String, String),
    TableRemoveRow(String, String, usize),
    /// A host name picker's list opens in a panel (api v61): the
    /// application reads the drawing's names of the table.
    HostPickerOpen(String, ocs_plugin_api::dialog::HostTable),
    /// Opens or closes a panel's drawing colour list (api v61).
    CadColorToggle(String, String),
    /// A drawing colour picked in a panel (api v61).
    CadColorPick(String, String, ocs_plugin_api::dialog::CadColor),
    /// The user's typing, cursor move or selection in a panel's text area
    /// (api v62).
    TextAreaAction(String, String, iced::widget::text_editor::Action),
    /// A header click sorting a panel table's rows on screen (api v63):
    /// panel, table, column.
    TableSort(String, String, usize),
    /// A press on a table row (API v58): panel, table, row index in the
    /// rows the plugin sent. The application tells a click from a double
    /// click.
    TableRowClick(String, String, usize),
    SectionToggle(String, String),
    /// Raw pointer transition on a plugin scene surface (api v29): the
    /// canvas resolved the scene-space position and the topmost element;
    /// the app's `PanelEventRouter` owns the semantics (click vs drag,
    /// coalescing, settle/cancel) and delivery to the owning plugin.
    SurfacePointer {
        owner: String,
        panel: String,
        pointer: crate::ui::panel_events::Pointer,
        element: Option<ocs_plugin_api::scene::StableId>,
        pos: ocs_plugin_api::scene::Vec2,
    },
    /// A widget row was ACTIVATED on a plugin widget surface (api v29).
    WidgetNodeActivated {
        owner: String,
        panel: String,
        node: ocs_plugin_api::scene::StableId,
    },
    /// An expand affordance was toggled on a plugin widget surface; the
    /// dispatch decides host-local toggle vs `NodeExpanded` notification
    /// (only expanding an `Unloaded` row needs the plugin).
    WidgetExpandToggled {
        owner: String,
        panel: String,
        node: ocs_plugin_api::scene::StableId,
    },
    /// A keystroke in a table cell editor: host-local draft state only.
    TableCellDraft {
        owner: String,
        panel: String,
        row: ocs_plugin_api::scene::StableId,
        column: ocs_plugin_api::scene::StableId,
        text: String,
    },
    /// A table cell editor was submitted: the typed-commit rule runs and
    /// a successful commit notifies `SurfaceEvent::CellEdited`.
    TableCellCommitted {
        owner: String,
        panel: String,
        row: ocs_plugin_api::scene::StableId,
        column: ocs_plugin_api::scene::StableId,
    },
    /// A table cell editor gained focus: host-local selection.
    TableCellSelected {
        owner: String,
        panel: String,
        row: ocs_plugin_api::scene::StableId,
        column: ocs_plugin_api::scene::StableId,
    },

    // ── Host-paged tables (api v51, S08) ─────────────────────────────────
    /// A keystroke in a host-paged table cell: host-local draft state only.
    /// Only Enter commits a draft; leaving the cell drops it.
    HostTableCellDraft(String, String, usize, usize, String),
    /// Enter in a host-paged table cell: the commit. A directly bound
    /// column is written by the host itself; another column reaches the
    /// panel's owner plugin as a `table_edit` action.
    HostTableCellCommit(String, String, usize, usize),
    /// A press on a host-paged table row's key cell; the second press on
    /// the same row within the double-click window activates the row (the
    /// owner plugin receives the `activate` action).
    HostTableRowClick(String, String, usize),
    /// An expand affordance toggled on a host-paged table row (tree rows).
    HostTableExpand(String, String, usize),
    /// The table asked for the next page of a host-paged table.
    HostTableFetchNext(String, String),
}

impl PluginPanelMsg {
    /// The panel and the control this message uses, for the messages that a
    /// client of the automation API can cause.
    pub fn used_control(&self) -> Option<(&str, &str)> {
        match self {
            Self::ButtonClick(panel, id, ..)
            | Self::RowPart(panel, id, ..)
            | Self::TextChange(panel, id, ..)
            | Self::Submit(panel, id)
            | Self::BoolToggle(panel, id, ..)
            | Self::ChoiceSelect(panel, id, ..)
            | Self::ListSelect(panel, id, ..)
            | Self::ListRightClick(panel, id, ..)
            | Self::ListToggle(panel, id, ..)
            | Self::SliderChange(panel, id, ..)
            | Self::CadColorPick(panel, id, ..) => Some((panel, id)),
            _ => None,
        }
    }
}

mod fill_column;
mod host_pickers;
mod search_choice;
mod popup;
mod tabs;
mod text_area;
mod tooltips;
mod typing;

pub use typing::Typing;

#[cfg(test)]
mod tests;

/// The action Enter in a panel's text field sends (API v94), named like a
/// dialog's Enter.
pub const SUBMIT: &str = "submit";

/// What a panel edit tells the plugin that owns the panel.
pub struct PanelEvent {
    pub panel: String,
    pub control: String,
    pub action: &'static str,
    pub value: Option<DialogValue>,
}

/// Applies a message that only edits a dock panel's values. Answers the
/// event to send the panel's plugin, if any, or hands the message back when
/// it needs the application.
pub fn edit_panels(
    panels: &mut std::collections::BTreeMap<String, PluginPanelState>,
    msg: PluginPanelMsg,
) -> Result<Option<PanelEvent>, PluginPanelMsg> {
    let event = |panel: String, control: String, action, value| {
        Ok(Some(PanelEvent {
            panel,
            control,
            action,
            value,
        }))
    };
    if !typing::goes_on_typing(&msg) {
        panels.values_mut().for_each(PluginPanelState::end_typing);
    }
    match msg {
        PluginPanelMsg::TextChange(panel_id, control_id, val) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.enter_text(&control_id, val.clone());
            }
            event(panel_id, control_id, "change", Some(DialogValue::Text(val)))
        }
        PluginPanelMsg::Submit(panel_id, control_id) => {
            // The keys before it went out as `change` one by one.
            let value = panels.get(&panel_id).and_then(|panel| {
                let text = panel.text_values.get(&control_id).cloned().map(DialogValue::Text);
                let path = || panel.file_values.get(&control_id).cloned().map(DialogValue::FilePath);
                text.or_else(path)
            });
            event(panel_id, control_id, SUBMIT, value)
        }
        PluginPanelMsg::BoolToggle(panel_id, control_id, checked) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                // Opening a popup closes the panel's other ones.
                if checked {
                    for other in crate::ui::window::plugin_dialog::popup_ids(&panel.def.controls) {
                        if other != control_id {
                            panel.bool_values.insert(other, false);
                        }
                    }
                }
                panel.bool_values.insert(control_id.clone(), checked);
            }
            event(panel_id, control_id, "change", Some(DialogValue::Bool(checked)))
        }
        PluginPanelMsg::RowPart(panel_id, control_id, action) => event(panel_id, control_id, action, None),
        PluginPanelMsg::Pointer(panel_id, control_id, action, points) => event(
            panel_id,
            control_id,
            action,
            Some(DialogValue::PreviewPoints(points)),
        ),
        PluginPanelMsg::ChoiceSelect(panel_id, control_id, index, text) => {
            let panel = panels.get_mut(&panel_id);
            let text = if text.is_empty() {
                panel
                    .as_ref()
                    .map(|p| p.choice_option_text(&control_id, index))
                    .unwrap_or_default()
            } else {
                text
            };
            if let Some(panel) = panel {
                panel.choice_values.insert(control_id.clone(), index);
            }
            event(panel_id, control_id, "change", Some(DialogValue::Choice { index, text }))
        }
        PluginPanelMsg::TableSort(panel_id, table_id, column) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.table_sorts.toggle(&table_id, column);
            }
            Ok(None)
        }
        PluginPanelMsg::TextAreaAction(panel_id, control_id, action) => {
            let Some(panel) = panels.get_mut(&panel_id) else {
                return Ok(None);
            };
            let Some(text) = panel.text_areas.perform(&control_id, action) else {
                return Ok(None);
            };
            panel.enter_text(&control_id, text.clone());
            event(panel_id, control_id, "change", Some(DialogValue::Text(text)))
        }
        PluginPanelMsg::CadColorToggle(panel_id, control_id) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.host_pickers.toggle_color(&control_id);
            }
            Ok(None)
        }
        PluginPanelMsg::CadColorPick(panel_id, control_id, color) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.host_pickers.close_color();
                panel
                    .text_values
                    .insert(control_id.clone(), color.to_string());
            }
            event(
                panel_id,
                control_id,
                "change",
                Some(DialogValue::CadColor(color)),
            )
        }
        PluginPanelMsg::SliderChange(panel_id, control_id, val) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.enter_text(&control_id, val.to_string());
            }
            event(panel_id, control_id, "change", Some(DialogValue::Number(val)))
        }
        PluginPanelMsg::SectionToggle(panel_id, section_id) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                if !panel.collapsed_sections.remove(&section_id) {
                    panel.collapsed_sections.insert(section_id);
                }
            }
            Ok(None)
        }
        PluginPanelMsg::TableCellChange(panel_id, table_id, row, col, val) => {
            let mut rows_now = Vec::new();
            if let Some(rows) = panels
                .get_mut(&panel_id)
                .and_then(|panel| panel.table_values.get_mut(&table_id))
            {
                if let Some(cell) = rows.get_mut(row).and_then(|r| r.get_mut(col)) {
                    *cell = val;
                }
                rows_now = rows.clone();
            }
            event(panel_id, table_id, "cell_change", Some(DialogValue::Table(rows_now)))
        }
        PluginPanelMsg::TableFillColumn(panel_id, table_id, row, col) => {
            let mut rows_now = Vec::new();
            if let Some(rows) = panels
                .get_mut(&panel_id)
                .and_then(|panel| panel.table_values.get_mut(&table_id))
            {
                fill_table_column(rows, row, col);
                rows_now = rows.clone();
            }
            event(panel_id, table_id, "cell_change", Some(DialogValue::Table(rows_now)))
        }
        PluginPanelMsg::TableAddRow(panel_id, table_id) => {
            let mut rows_now = Vec::new();
            if let Some(panel) = panels.get_mut(&panel_id) {
                let col_count = table_columns(&panel.def.controls, &table_id).unwrap_or(2);
                let rows = panel.table_values.entry(table_id.clone()).or_default();
                rows.push(vec![String::new(); col_count]);
                rows_now = rows.clone();
            }
            event(panel_id, table_id, "add_row", Some(DialogValue::Table(rows_now)))
        }
        PluginPanelMsg::TableRemoveRow(panel_id, table_id, row_idx) => {
            let mut rows_now = Vec::new();
            if let Some(rows) = panels
                .get_mut(&panel_id)
                .and_then(|panel| panel.table_values.get_mut(&table_id))
            {
                if row_idx < rows.len() {
                    rows.remove(row_idx);
                }
                rows_now = rows.clone();
            }
            event(panel_id, table_id, "remove_row", Some(DialogValue::Table(rows_now)))
        }
        PluginPanelMsg::FilePicked(panel_id, control_id, path) => {
            let Some(path) = path else {
                return Ok(None);
            };
            let path = path.to_string_lossy().to_string();
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.file_values.insert(control_id.clone(), path.clone());
            }
            event(panel_id, control_id, "file_picked", Some(DialogValue::FilePath(path)))
        }
        PluginPanelMsg::FileTextChange(panel_id, control_id, val) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.enter_path(&control_id, val.clone());
            }
            event(panel_id, control_id, "change", Some(DialogValue::FilePath(val)))
        }
        PluginPanelMsg::HostTableCellDraft(panel_id, table_id, row, column, val) => {
            // Host-local draft state only: the draft never reaches the
            // plugin, and only Enter commits it.
            if let Some(panel) = panels.get_mut(&panel_id) {
                if let Some(table) = panel.host_tables.get_mut(&table_id) {
                    table.drafts.insert(format!("{row}:{column}"), val);
                }
            }
            Ok(None)
        }
        PluginPanelMsg::HostTableCellCommit(panel_id, table_id, row, column) => {
            // The draft is kept: the application reads it when it runs the
            // commit (the host's write or the owner's `table_edit`
            // action) and clears it afterwards.
            Err(PluginPanelMsg::HostTableCellCommit(
                panel_id,
                table_id,
                row,
                column,
            ))
        }
        PluginPanelMsg::HostTableRowClick(panel_id, table_id, row) => {
            Err(PluginPanelMsg::HostTableRowClick(panel_id, table_id, row))
        }
        PluginPanelMsg::HostTableExpand(panel_id, table_id, row) => {
            Err(PluginPanelMsg::HostTableExpand(panel_id, table_id, row))
        }
        PluginPanelMsg::HostTableFetchNext(panel_id, table_id) => {
            Err(PluginPanelMsg::HostTableFetchNext(panel_id, table_id))
        }
        other => Err(other),
    }
}

/// How many columns the table `target` has, searched through nested rows,
/// columns and field groups.
fn table_columns(controls: &[DialogControl], target: &str) -> Option<usize> {
    controls.iter().find_map(|control| match control {
        DialogControl::Table { id, headers, .. } | DialogControl::TypedTable { id, headers, .. }
            if id == target =>
        {
            Some(headers.len())
        }
        DialogControl::Fields { controls, .. }
        | DialogControl::Row { controls, .. }
        | DialogControl::Column { controls, .. }
        | DialogControl::Sized { controls, .. }
        | DialogControl::Scroll { controls, .. }
        | DialogControl::Tabs {
            pages: controls, ..
        }
        | DialogControl::Popup { controls, .. } => table_columns(controls, target),
        _ => None,
    })
}
