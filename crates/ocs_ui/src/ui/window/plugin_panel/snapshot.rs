//! The snapshot of a panel's form its plugin reads: every value the panel
//! holds, and what is wrong with it.

use std::collections::{HashMap, HashSet};

use ocs_plugin_api::dialog::{DialogControl, DialogValue, PanelSnapshot};

use super::PluginPanelState;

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

/// The walk over a panel's controls that collects their values.
struct SnapshotWalk<'s> {
    state: &'s PluginPanelState,
    raw_text: HashMap<String, String>,
    ids: HashSet<String>,
    expected: HashMap<String, SnapshotValueKind>,
    field_ids: HashSet<String>,
    errors: Vec<String>,
    /// Current `Fields`/`Row`/`Column` nesting depth.
    depth: usize,
    /// Total table cells copied into this snapshot so far.
    cells: usize,
}

impl<'s> SnapshotWalk<'s> {
    fn new(state: &'s PluginPanelState) -> Self {
        Self {
            state,
            raw_text: HashMap::new(),
            ids: HashSet::new(),
            expected: HashMap::new(),
            field_ids: HashSet::new(),
            errors: Vec::new(),
            depth: 0,
            cells: 0,
        }
    }

    /// Keeps the raw input of the control `id`, length-capped (the panel state
    /// keeps the real value; the copy in the snapshot is truncated and honestly
    /// reported).
    fn keep_raw(&mut self, id: &str, raw: &str) {
        let raw = if raw.chars().count() <= MAX_SNAPSHOT_VALUE_LEN {
            raw.to_string()
        } else {
            self.errors.push(format!(
                "value for control id '{id}' exceeds the snapshot length budget; truncated"
            ));
            raw.chars().take(MAX_SNAPSHOT_VALUE_LEN).collect()
        };
        self.raw_text.insert(id.to_string(), raw);
    }

    fn declare(&mut self, id: &str, value_kind: Option<SnapshotValueKind>) {
        if id.trim().is_empty() {
            self.errors.push("control has a missing id".to_string());
        }
        if !self.ids.insert(id.to_string()) {
            self.errors.push(format!("duplicate control id '{id}'"));
        }
        if let Some(kind) = value_kind {
            self.expected.entry(id.to_string()).or_insert(kind);
        }
    }

    /// Adds the values of `controls`, and of the controls in them, to `values`.
    fn controls(&mut self, controls: &[DialogControl], values: &mut HashMap<String, DialogValue>) {
        for control in controls {
            self.control(control, values);
        }
    }

    fn control(&mut self, control: &DialogControl, values: &mut HashMap<String, DialogValue>) {
        let state = self.state;
        match control {
            DialogControl::InfoText { .. } | DialogControl::StyledText { .. } => {}
            // An image is display, not a form value.
            DialogControl::Svg { id, .. } | DialogControl::ImageButton { id, .. } => {
                self.declare(id, None);
            }
            // A label's text may be rewritten through `text_values`;
            // it is display, not a form value.
            DialogControl::Label { id, .. } => {
                self.declare(id, Some(SnapshotValueKind::Text));
            }
            DialogControl::Button { id, .. } | DialogControl::StyledButton { id, .. } => {
                self.declare(id, None);
            }
            // A host-paged table is display state the host serves;
            // it is no form value of the plugin's.
            DialogControl::HostPagedTable { id, .. }
            | DialogControl::Sketch { id, .. }
            | DialogControl::Map { id, .. } => {
                self.declare(id, None);
            }
            DialogControl::Text { id, .. }
            | DialogControl::Password { id, .. }
            | DialogControl::Date { id, .. } => {
                self.declare(id, Some(SnapshotValueKind::Text));
                if let Some(raw) = state.text_values.get(id) {
                    self.keep_raw(id, raw);
                    values.insert(id.clone(), DialogValue::Text(raw.clone()));
                } else {
                    self.errors.push(format!("missing text value for control id '{id}'"));
                }
            }
            DialogControl::Number { id, .. } | DialogControl::Slider { id, .. } => {
                self.declare(id, Some(SnapshotValueKind::Number));
                if let Some(raw) = state.text_values.get(id) {
                    self.keep_raw(id, raw);
                    match crate::ui::window::plugin_dialog::plugin_number(raw) {
                        Some(number) => {
                            values.insert(id.clone(), DialogValue::Number(number));
                        }
                        _ => self.errors.push(format!(
                            "invalid finite number for control id '{id}': '{raw}'"
                        )),
                    }
                } else {
                    self.errors.push(format!("missing number value for control id '{id}'"));
                }
            }
            DialogControl::Checkbox { id, .. } => {
                self.declare(id, Some(SnapshotValueKind::Bool));
                if let Some(value) = state.bool_values.get(id) {
                    values.insert(id.clone(), DialogValue::Bool(*value));
                } else {
                    self.errors.push(format!("missing checkbox value for control id '{id}'"));
                }
            }
            DialogControl::ListRow { id, mark, .. } => {
                let kind = mark.map(|_| SnapshotValueKind::Bool);
                self.declare(id, kind);
                if mark.is_some() {
                    if let Some(value) = state.bool_values.get(id) {
                        values.insert(id.clone(), DialogValue::Bool(*value));
                    } else {
                        self.errors.push(format!("missing mark value for control id '{id}'"));
                    }
                }
            }
            DialogControl::Choice { id, options, .. }
            | DialogControl::RadioGroup { id, options, .. } => self.choice_value(id, options, values),
            DialogControl::ListBox {
                id,
                options,
                multi_select,
                ..
            } => self.list_box_value(id, options, *multi_select, values),
            // A host picker's name and a drawing colour (api v61)
            // are kept as text.
            DialogControl::HostPicker { id, .. } | DialogControl::TextArea { id, .. } => {
                self.declare(id, Some(SnapshotValueKind::Text));
                if let Some(name) = state.text_values.get(id) {
                    values.insert(id.clone(), DialogValue::Text(name.clone()));
                } else {
                    self.errors.push(format!("missing name value for control id '{id}'"));
                }
            }
            DialogControl::CadColorPicker { id, .. } => {
                self.declare(id, Some(SnapshotValueKind::Text));
                match state.text_values.get(id).map(|text| text.parse()) {
                    Some(Ok(color)) => {
                        values.insert(id.clone(), DialogValue::CadColor(color));
                    }
                    _ => self.errors.push(format!("missing colour value for control id '{id}'")),
                }
            }
            DialogControl::Color { id, .. } => {
                self.declare(id, Some(SnapshotValueKind::Color));
                if let Some(value) = state.color_values.get(id) {
                    values.insert(id.clone(), DialogValue::Color(*value));
                } else {
                    self.errors.push(format!("missing color value for control id '{id}'"));
                }
            }
            DialogControl::FilePicker { id, .. }
            | DialogControl::FolderPicker { id, .. } => {
                self.declare(id, Some(SnapshotValueKind::FilePath));
                if let Some(raw) = state.file_values.get(id) {
                    self.keep_raw(id, raw);
                    values.insert(id.clone(), DialogValue::FilePath(raw.clone()));
                } else {
                    self.errors.push(format!("missing file value for control id '{id}'"));
                }
            }
            DialogControl::Fields { id, controls, .. } => self.fields_value(id, controls, values),
            DialogControl::Table { id, .. } | DialogControl::TypedTable { id, .. } => {
                self.table_value(id, values)
            }
            DialogControl::Row { controls, .. }
            | DialogControl::Column { controls, .. }
            | DialogControl::Sized { controls, .. }
            | DialogControl::Scroll { controls, .. }
            | DialogControl::Tabs {
                pages: controls, ..
            }
            | DialogControl::Popup { controls, .. } => self.container_value(control, controls, values),
        }
    }

    /// The option a dropdown or a radio group stands on.
    fn choice_value(
        &mut self,
        id: &str,
        options: &[String],
        values: &mut HashMap<String, DialogValue>,
    ) {
        let state = self.state;
        self.declare(id, Some(SnapshotValueKind::Choice));
        // Options replaced at run time are the ones shown.
        let options = state.dynamic_choice_options.get(id).map_or(options, Vec::as_slice);
        if let Some(index) = state.choice_values.get(id).copied() {
            if let Some(text) = options.get(index) {
                values.insert(
                    id.to_string(),
                    DialogValue::Choice {
                        index,
                        text: text.clone(),
                    },
                );
            } else {
                self.errors.push(format!(
                    "invalid choice index {index} for control id '{id}' with {} options",
                    options.len()
                ));
            }
        } else {
            self.errors.push(format!("missing choice value for control id '{id}'"));
        }
    }

    /// The row or rows picked in a list.
    fn list_box_value(
        &mut self,
        id: &str,
        options: &[String],
        multi_select: bool,
        values: &mut HashMap<String, DialogValue>,
    ) {
        let state = self.state;
        let options = state.dynamic_choice_options.get(id).map_or(options, Vec::as_slice);
        if multi_select {
            self.declare(id, Some(SnapshotValueKind::MultiChoice));
            if let Some(indices) = state.multi_choice_values.get(id) {
                let texts = indices
                    .iter()
                    .filter_map(|&i| options.get(i).cloned())
                    .collect();
                values.insert(
                    id.to_string(),
                    DialogValue::MultiChoice {
                        indices: indices.clone(),
                        texts,
                    },
                );
            } else {
                self.errors.push(format!("missing listbox selection for control id '{id}'"));
            }
        } else {
            self.declare(id, Some(SnapshotValueKind::Choice));
            if let Some(index) = state.choice_values.get(id).copied() {
                if let Some(text) = options.get(index) {
                    values.insert(
                        id.to_string(),
                        DialogValue::Choice {
                            index,
                            text: text.clone(),
                        },
                    );
                } else if !options.is_empty() {
                    self.errors.push(format!(
                        "invalid choice index {index} for control id '{id}' with {} options",
                        options.len()
                    ));
                }
            } else {
                self.errors.push(format!("missing listbox value for control id '{id}'"));
            }
        }
    }

    /// The values of a field group, under its own id.
    fn fields_value(
        &mut self,
        id: &str,
        controls: &[DialogControl],
        values: &mut HashMap<String, DialogValue>,
    ) {
        self.declare(id, None);
        self.field_ids.insert(id.to_string());
        if self.depth >= MAX_SNAPSHOT_FIELDS_DEPTH {
            self.errors.push(format!(
                "fields '{id}' exceed the snapshot depth budget; skipped"
            ));
        } else {
            self.depth += 1;
            let mut field_values = HashMap::new();
            self.controls(controls, &mut field_values);
            self.depth -= 1;
            values.insert(id.to_string(), DialogValue::Fields(field_values));
        }
    }

    /// A table's rows, as many as the budget leaves room for.
    fn table_value(&mut self, id: &str, values: &mut HashMap<String, DialogValue>) {
        let state = self.state;
        self.declare(id, Some(SnapshotValueKind::Table));
        if let Some(rows) = state.table_values.get(id) {
            let total: usize = rows.iter().map(|row| row.len()).sum();
            let over_rows = rows.len() > MAX_SNAPSHOT_TABLE_ROWS;
            let over_cells = self.cells + total > MAX_SNAPSHOT_TABLE_CELLS;
            if !over_rows && !over_cells {
                self.cells += total;
                values.insert(id.to_string(), DialogValue::Table(rows.clone()));
            } else {
                // Keep whole rows until one of the caps
                // lands; the plugin sees which rows exist
                // via the error entry.
                let mut kept_rows = Vec::new();
                let mut kept_cells = 0usize;
                for row in rows {
                    if kept_rows.len() >= MAX_SNAPSHOT_TABLE_ROWS
                        || self.cells + kept_cells + row.len()
                            > MAX_SNAPSHOT_TABLE_CELLS
                    {
                        break;
                    }
                    kept_cells += row.len();
                    kept_rows.push(row.clone());
                }
                self.cells += kept_cells;
                self.errors.push(format!(
                    "table '{id}' exceeds the snapshot budget ({} rows, {total} \
                     cells); kept {} rows",
                    rows.len(),
                    kept_rows.len()
                ));
                values.insert(id.to_string(), DialogValue::Table(kept_rows));
            }
        } else {
            self.errors.push(format!("missing table value for control id '{id}'"));
        }
    }

    /// The controls a layout holds, after the value a tab strip or a popup has
    /// of its own.
    fn container_value(
        &mut self,
        control: &DialogControl,
        controls: &[DialogControl],
        values: &mut HashMap<String, DialogValue>,
    ) {
        let state = self.state;
        // A tab strip's value is its selected tab.
        if let DialogControl::Tabs { id, labels, .. } = control {
            self.declare(id, Some(SnapshotValueKind::Choice));
            let index = state.choice_values.get(id).copied().unwrap_or(0);
            if let Some(text) = labels.get(index) {
                let text = text.clone();
                values.insert(id.clone(), DialogValue::Choice { index, text });
            }
        }
        // A popup's value is whether it is open.
        if let DialogControl::Popup { id, .. } = control {
            self.declare(id, Some(SnapshotValueKind::Bool));
            let open = state.bool_values.get(id).copied().unwrap_or(false);
            values.insert(id.clone(), DialogValue::Bool(open));
        }
        if self.depth >= MAX_SNAPSHOT_FIELDS_DEPTH {
            self.errors.push(
                "controls exceed the snapshot depth budget; skipped".to_string(),
            );
        } else {
            self.depth += 1;
            self.controls(controls, values);
            self.depth -= 1;
        }
    }

    fn validate_state_ids<'a>(
        &mut self,
        state_ids: impl IntoIterator<Item = &'a String>,
        state_name: &str,
        allowed: &[SnapshotValueKind],
    ) {
        for id in state_ids {
            match self.expected.get(id) {
                Some(kind) if allowed.contains(kind) => {}
                Some(_) => self.errors.push(format!(
                    "invalid {state_name} state type for control id '{id}'"
                )),
                None if self.ids.contains(id) => self.errors.push(format!(
                    "invalid {state_name} state type for control id '{id}'"
                )),
                None => self.errors.push(format!("unknown or stale {state_name} state id '{id}'")),
            }
        }
    }
}

impl PluginPanelState {
    /// Capture the complete current form state without changing the panel or document.
    ///
    /// Raw input is retained alongside typed values so partially-entered numbers are
    /// never replaced by a default or a lossy parse. Any validation error makes the
    /// snapshot unsuitable for submission; the plugin-facing submit path must reject it.
    pub fn snapshot(&self, tab_id: u64) -> PanelSnapshot {
        let mut walk = SnapshotWalk::new(self);
        let mut values = HashMap::new();
        walk.controls(&self.def.controls, &mut values);

        walk.validate_state_ids(
            self.text_values.keys(),
            "text_values",
            &[SnapshotValueKind::Text, SnapshotValueKind::Number],
        );
        walk.validate_state_ids(
            self.bool_values.keys(),
            "bool_values",
            &[SnapshotValueKind::Bool],
        );
        walk.validate_state_ids(
            self.choice_values.keys(),
            "choice_values",
            &[SnapshotValueKind::Choice],
        );
        walk.validate_state_ids(
            self.multi_choice_values.keys(),
            "multi_choice_values",
            &[SnapshotValueKind::MultiChoice],
        );
        walk.validate_state_ids(
            self.color_values.keys(),
            "color_values",
            &[SnapshotValueKind::Color],
        );
        walk.validate_state_ids(
            self.file_values.keys(),
            "file_values",
            &[SnapshotValueKind::FilePath],
        );
        walk.validate_state_ids(
            self.table_values.keys(),
            "table_values",
            &[SnapshotValueKind::Table],
        );
        for id in &self.collapsed_sections {
            if !walk.field_ids.contains(id) {
                if walk.ids.contains(id) {
                    walk.errors.push(format!(
                        "invalid collapsed_sections state type for control id '{id}'"
                    ));
                } else {
                    walk.errors.push(format!(
                        "unknown or stale collapsed_sections state id '{id}'"
                    ));
                }
            }
        }

        let SnapshotWalk { raw_text, mut errors, .. } = walk;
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
}
