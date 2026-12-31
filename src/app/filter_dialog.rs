//! FILTER: the advanced selection filter (#2611). All / any of its rows,
//! groups one level deep with their own all / any, NOT per row, the filter
//! read back as a sentence and a live result by type and layer. It runs on
//! the same engine as Quick Select, whose "Advanced…" opens it with the
//! Quick Select conditions as groups.

use super::{
    Message, OpenCADStudio, QSelectPropertyChoice, QSelectResult, QSelectScope, QSelectTarget,
};
pub use crate::filter::dialog_state::{FilterBucket, FilterDialogState, FilterRow, FilterSeed};
use crate::filter::{Condition, Filter, Group, Item, Match, Op};
use document::Handle;
use iced::Task;
use std::borrow::Cow;
#[cfg(test)]
use crate::app::update::qselect::QSelectMsg;
pub use crate::ui::messages::{FilterMsg, FilterRowEdit};
use crate::command::result::HostRequest;

/// An Import reader: the saved filters of a file (name, filter).
#[cfg(not(target_arch = "wasm32"))]
type SavedFiltersReader = fn(&std::path::Path) -> Option<Vec<(String, Filter)>>;

/// The Import reader: the saved filters of the file, or none when it
/// cannot be read or has none in the form Export writes.
#[cfg(not(target_arch = "wasm32"))]
fn read_saved_filters(path: &std::path::Path) -> Option<Vec<(String, Filter)>> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| {
            value.get("filters")?.as_array().map(|list| {
                list.iter()
                    .filter_map(|item| {
                        // The names Save as accepts: trimmed, not empty.
                        let name = item.get("name")?.as_str()?.trim().to_string();
                        if name.is_empty() {
                            return None;
                        }
                        let filter = serde_json::from_value(item.get("filter")?.clone()).ok()?;
                        Some((name, filter))
                    })
                    .collect()
            })
        })
}

/// A new row: over objects, any type; over layers there is no type, so it
/// starts on the name (#2610 mockup).
fn new_row(state: &FilterDialogState) -> Condition {
    if state.layer_filter.is_some() {
        // "Name = *": every layer until the row is narrowed.
        Condition {
            property: Some("name".into()),
            value: "*".into(),
            ..Default::default()
        }
    } else {
        Condition::default()
    }
}

/// Remove a condition, and with its last one its group.
fn remove_row(state: &mut FilterDialogState, row: FilterRow) {
    match row {
        FilterRow::Root(i) if i < state.filter.items.len() => {
            state.filter.items.remove(i);
        }
        FilterRow::Group(g, i) => {
            if let Some(Item::Group(group)) = state.filter.items.get_mut(g) {
                if i < group.conditions.len() {
                    group.conditions.remove(i);
                }
                if group.conditions.is_empty() {
                    state.filter.items.remove(g);
                }
            }
        }
        FilterRow::Root(_) => {}
    }
}

/// Live result lines shown per kind.
const RESULT_LINES: usize = 6;

/// The types a filter's rows name, each once.
fn sample_type_of(filter: &Filter) -> Vec<String> {
    let mut types: Vec<String> = Vec::new();
    let mut note = |c: &Condition| {
        if let Some(t) = &c.type_filter {
            if !types.contains(t) {
                types.push(t.clone());
            }
        }
    };
    for item in &filter.items {
        match item {
            Item::Condition(c) => note(c),
            Item::Group(g) => g.conditions.iter().for_each(&mut note),
        }
    }
    types
}

/// A condition that says nothing yet.
fn blank(c: &Condition) -> bool {
    c.property.is_none() && c.type_filter.is_none() && !c.negate
}

/// Whether the filter has no condition that says anything yet.
fn is_blank(filter: &Filter) -> bool {
    filter.items.iter().all(|item| match item {
        Item::Condition(c) => blank(c),
        Item::Group(g) => g.conditions.iter().all(blank),
    })
}

/// Rows from a picked object go into `filter` (#2611): into an empty filter
/// as its rows; beside rows of the same type (or none) as more rows; next
/// to rows of another type as a group of their own, the rows already there
/// becoming a group too and the filter matching any of them.
/// Returns false, leaving the filter as it is, when the rows cannot join it
/// without making it match nothing.
pub fn add_sample(filter: &mut Filter, rows: Vec<Condition>) -> bool {
    if rows.is_empty() {
        return true;
    }
    if is_blank(filter) {
        filter.root = Match::All;
        filter.items = rows.into_iter().map(Item::Condition).collect();
        return true;
    }
    let sample_type = rows.iter().find_map(|c| c.type_filter.clone());
    let has_groups = filter
        .items
        .iter()
        .any(|item| matches!(item, Item::Group(_)));
    let types = sample_type_of(filter);
    let same_type = types.iter().all(|t| Some(t) == sample_type.as_ref());
    if filter.root == Match::All && !has_groups && same_type {
        for row in rows {
            if !filter
                .items
                .iter()
                .any(|item| matches!(item, Item::Condition(c) if *c == row))
            {
                filter.items.push(Item::Condition(row));
            }
        }
        return true;
    }
    // Groups do not nest: under "all of" with groups already there, another
    // type's group would have to match both types at once.
    if filter.root == Match::All && has_groups && !same_type {
        return false;
    }
    if filter.root == Match::All && !has_groups {
        let before: Vec<Condition> = filter
            .items
            .drain(..)
            .filter_map(|item| match item {
                Item::Condition(c) if !blank(&c) => Some(c),
                _ => None,
            })
            .collect();
        filter.items.push(Item::Group(Group {
            mode: Match::All,
            conditions: before,
        }));
        filter.root = Match::Any;
    }
    filter.items.push(Item::Group(Group {
        mode: Match::All,
        conditions: rows,
    }));
    true
}

/// Window…: Quick Select or FILTER steps aside while the objects to search
/// in are picked (a window, a crossing, picks); Enter brings the dialog
/// back with them as the selection and "Selection" as the scope (#2611
/// mockup: "Searching only the N selected objects").
struct ScopeWindowCommand {
    qselect: Option<Box<super::QSelectState>>,
    filter: Option<Box<FilterDialogState>>,
    tab_id: u64,
    picked: bool,
}

impl ScopeWindowCommand {
    fn finish(&mut self) -> crate::command::CmdResult {
        use crate::command::CmdResult;
        let picked = self.picked;
        if let Some(mut state) = self.qselect.take() {
            if picked {
                state.scope = QSelectScope::CurrentSelection;
            }
            return CmdResult::Request(HostRequest::QSelectSample {
                state,
                tab_id: self.tab_id,
                handle: None,
            });
        }
        if let Some(mut state) = self.filter.take() {
            if picked {
                state.scope = QSelectScope::CurrentSelection;
            }
            return CmdResult::Request(HostRequest::FilterSample {
                state,
                tab_id: self.tab_id,
                handle: None,
            });
        }
        CmdResult::Cancel
    }
}

impl crate::command::CadCommand for ScopeWindowCommand {
    fn name(&self) -> &'static str {
        if self.qselect.is_some() {
            "QSELECT"
        } else {
            "FILTER"
        }
    }
    fn prompt(&self) -> String {
        format!("{}  {}", self.name(), crate::t!("Select objects:"))
    }
    fn on_point(&mut self, _point: glam::DVec3) -> crate::command::CmdResult {
        crate::command::CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> crate::command::CmdResult {
        self.finish()
    }
    fn on_escape(&mut self) -> crate::command::CmdResult {
        self.picked = false;
        self.finish()
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for ScopeWindowCommand {
    fn is_selection_gathering(&self) -> bool {
        true
    }
    // Windows and picks add up in the selection until Enter, as at any
    // "Select objects:" prompt.
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> crate::command::CmdResult {
        self.picked |= !handles.is_empty();
        crate::command::CmdResult::NeedPoint
    }
}

/// Export / Import: the file to write the saved filters to, or read from.
fn pick_filters_file(save: bool) -> Task<Message> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Task::perform(
            crate::io::pick_selection_filters_path(save),
            move |path| match path {
                Some(path) if save => Message::FilterDialog(FilterMsg::ExportTo(path)),
                Some(path) => Message::FilterDialog(FilterMsg::ImportFrom(path)),
                None => Message::Noop,
            },
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = save;
        Task::none()
    }
}

/// The pick behind FILTER's From object: the dialog waits in the command
/// and comes back with the object, or without one on Enter or Esc.
struct FilterSampleCommand {
    state: Option<Box<FilterDialogState>>,
    tab_id: u64,
}

impl FilterSampleCommand {
    fn finish(&mut self, handle: Option<Handle>) -> crate::command::CmdResult {
        match self.state.take() {
            Some(state) => crate::command::CmdResult::Request(HostRequest::FilterSample {
                state,
                tab_id: self.tab_id,
                handle,
            }),
            None => crate::command::CmdResult::Cancel,
        }
    }
}

impl crate::command::CadCommand for FilterSampleCommand {
    fn name(&self) -> &'static str {
        "FILTER"
    }
    fn prompt(&self) -> String {
        format!("FILTER  {}", crate::t!("Select object:"))
    }
    fn needs_entity_pick(&self) -> bool {
        true
    }
    fn on_entity_pick(&mut self, handle: Handle, _point: glam::DVec3) -> crate::command::CmdResult {
        if handle.is_null() {
            crate::command::CmdResult::NeedPoint
        } else {
            self.finish(Some(handle))
        }
    }
    fn on_point(&mut self, _point: glam::DVec3) -> crate::command::CmdResult {
        crate::command::CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> crate::command::CmdResult {
        self.finish(None)
    }
    fn on_escape(&mut self) -> crate::command::CmdResult {
        self.finish(None)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }
}

impl crate::command::EntityPickOptions for FilterSampleCommand {
    fn entity_pick_includes_fills(&self) -> bool {
        true
    }
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
}

impl OpenCADStudio {
    pub(super) fn on_filter_message(&mut self, msg: FilterMsg) -> Task<Message> {
        match msg {
            FilterMsg::PickObject => self.filter_pick_object(),
            FilterMsg::Window => self.scope_window_pick(false),
            FilterMsg::Export => pick_filters_file(true),
            FilterMsg::Import => pick_filters_file(false),
            #[cfg(not(target_arch = "wasm32"))]
            FilterMsg::ExportTo(path) => {
                self.export_saved_filters(&path);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            FilterMsg::ImportFrom(path) => {
                self.import_saved_filters(&path)
            }
            #[cfg(not(target_arch = "wasm32"))]
            FilterMsg::ImportRead(tab_id, generation, filters) => {
                self.finish_saved_filters_import(tab_id, generation, filters);
                Task::none()
            }
            FilterMsg::FromLayer(name) => {
                self.filter_sample_layer(&name);
                self.filter_apply_sample();
                Task::none()
            }
            FilterMsg::ObjectsOnLayers => {
                let names: Vec<String> = self
                    .dialogs.filter_dialog
                    .as_ref()
                    .map(|state| state.by_layer.iter().map(|(n, _)| n.clone()).collect())
                    .unwrap_or_default();
                self.dialogs.filter_dialog = None;
                self.filter_open_for_layers(names.join(","));
                Task::none()
            }
            FilterMsg::SampleToggle(index) => {
                let Some(state) = self.dialogs.filter_dialog.as_mut() else {
                    return Task::none();
                };
                let Some(row) = state
                    .sample
                    .as_mut()
                    .and_then(|sample| sample.rows.get_mut(index))
                else {
                    return Task::none();
                };
                row.1 = !row.1;
                if !self.filter_apply_sample() {
                    if let Some(row) = self
                        .dialogs.filter_dialog
                        .as_mut()
                        .and_then(|state| state.sample.as_mut())
                        .and_then(|sample| sample.rows.get_mut(index))
                    {
                        row.1 = !row.1;
                    }
                }
                Task::none()
            }
            FilterMsg::SampleDone => {
                if let Some(state) = self.dialogs.filter_dialog.as_mut() {
                    state.sample = None;
                    state.sample_base = None;
                }
                Task::none()
            }
            FilterMsg::Open(seed) => {
                self.filter_open(seed.map(|seed| *seed));
                Task::none()
            }
            FilterMsg::Close => {
                let layers = self
                    .dialogs.filter_dialog
                    .take()
                    .is_some_and(|state| state.layer_filter.is_some());
                self.reset_modal_geometry();
                self.filter_refresh_live();
                if layers {
                    return Task::none();
                }
                if self.selection_ui.transparent_select.is_some() {
                    return self.finish_transparent_select(None);
                }
                self.return_to_block_dialog(false);
                Task::none()
            }
            FilterMsg::Apply => self.filter_apply(),
            FilterMsg::SaveLayerFilter => {
                self.save_layer_filter();
                Task::none()
            }
            FilterMsg::ShowLayers => {
                self.filter_show_layers();
                // The dialog is gone: a parked command or block dialog comes
                // back as it does on Close.
                if self.selection_ui.transparent_select.is_some() {
                    return self.finish_transparent_select(None);
                }
                self.return_to_block_dialog(false);
                Task::none()
            }
            FilterMsg::Saved(_)
            | FilterMsg::NewFilter
            | FilterMsg::SaveCopy
            | FilterMsg::Save
            | FilterMsg::SaveAsCommit
            | FilterMsg::DeleteSaved => {
                self.on_saved_filter_message(msg);
                Task::none()
            }
            msg => self.edit_open_filter(msg),
        }
    }

    /// The messages of the saved filters: load, name, save and delete.
    fn on_saved_filter_message(&mut self, msg: FilterMsg) {
        match msg {
            FilterMsg::Saved(name) => {
                let i = self.active_tab;
                if let Some((saved, filter)) =
                    super::saved_filters::find_saved_filter(&self.tabs[i].scene.session.document, &name)
                {
                    if let Some(state) = self.dialogs.filter_dialog.as_mut() {
                        state.saved_snapshot = Some(filter.clone());
                        state.filter = filter;
                        state.sample = None;
                        state.sample_base = None;
                        state.saved_name = Some(saved);
                        state.save_as = None;
                    }
                }
                self.filter_refresh_scope();
                self.filter_refresh_live();
            }
            FilterMsg::NewFilter => {
                if let Some(state) = self.dialogs.filter_dialog.as_mut() {
                    state.saved_name = None;
                    state.saved_snapshot = None;
                    state.save_as = None;
                }
            }
            FilterMsg::SaveCopy => {
                let Some(state) = self.dialogs.filter_dialog.as_ref() else {
                    return;
                };
                let typed = state
                    .save_as
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned);
                let name = match (typed, state.saved_name.as_ref()) {
                    (Some(typed), loaded) if loaded != Some(&typed) => typed,
                    (_, Some(loaded)) => (2..)
                        .map(|n| format!("{loaded} {n}"))
                        .find(|name| !state.saved.contains(name))
                        .unwrap_or_default(),
                    _ => return,
                };
                self.filter_save(name);
            }
            FilterMsg::Save => {
                let target = self.dialogs.filter_dialog.as_ref().and_then(|state| {
                    state
                        .save_as
                        .as_deref()
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned)
                        .or_else(|| state.saved_name.clone())
                });
                match target {
                    Some(name) => self.filter_save(name),
                    None => {
                        if let Some(state) = self.dialogs.filter_dialog.as_mut() {
                            state.save_as = Some(String::new());
                        }
                    }
                }
            }
            FilterMsg::SaveAsCommit => {
                let name = self
                    .dialogs.filter_dialog
                    .as_ref()
                    .and_then(|state| state.save_as.as_deref())
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned);
                if let Some(name) = name {
                    self.filter_save(name);
                }
            }
            FilterMsg::DeleteSaved => {
                let i = self.active_tab;
                let Some(name) = self
                    .dialogs.filter_dialog
                    .as_ref()
                    .and_then(|state| state.saved_name.clone())
                else {
                    return;
                };
                self.edit_saved_filters(i, "FILTER DELETE", |document| {
                    super::saved_filters::delete_saved_filter(document, &name);
                });
                let saved = self.saved_filter_names(i);
                if let Some(state) = self.dialogs.filter_dialog.as_mut() {
                    state.saved = saved;
                    state.saved_name = None;
                    state.saved_snapshot = None;
                }
            }
            _ => {}
        }
    }

    /// A change to the filter in the open dialog, or to how it is used.
    fn edit_open_filter(&mut self, msg: FilterMsg) -> Task<Message> {
        let Some(state) = self.dialogs.filter_dialog.as_mut() else {
            return Task::none();
        };
        let mut types_changed = None;
        if matches!(
            msg,
            FilterMsg::GroupMode(..)
                | FilterMsg::GroupRemove(_)
                | FilterMsg::AddCondition(_)
                | FilterMsg::AddGroup
                | FilterMsg::Edit(..)
        ) {
            // A row edited by hand while the picked object's list is open:
            // the ticked rows stay and the list closes, so the next tick
            // (which rebuilds from `sample_base`) cannot undo the edit.
            state.sample = None;
            state.sample_base = None;
        }
        match msg {
            FilterMsg::Root(mode) => {
                state.filter.root = mode;
                if let Some(base) = state.sample_base.as_mut() {
                    // The ticked rows may be able to join the filter now.
                    base.root = mode;
                    self.filter_apply_sample();
                    return Task::none();
                }
            }
            FilterMsg::GroupMode(g, mode) => {
                if let Some(Item::Group(group)) = state.filter.items.get_mut(g) {
                    group.mode = mode;
                }
            }
            FilterMsg::GroupRemove(g) => {
                if g < state.filter.items.len() {
                    state.filter.items.remove(g);
                }
            }
            FilterMsg::AddCondition(None) => {
                let row = new_row(state);
                state.filter.items.push(Item::Condition(row));
            }
            FilterMsg::AddCondition(Some(g)) => {
                let row = new_row(state);
                if let Some(Item::Group(group)) = state.filter.items.get_mut(g) {
                    group.conditions.push(row);
                }
            }
            FilterMsg::AddGroup => {
                let row = new_row(state);
                state.filter.items.push(Item::Group(Group {
                    mode: Match::Any,
                    conditions: vec![row],
                }))
            }
            FilterMsg::Edit(row, FilterRowEdit::Remove) => remove_row(state, row),
            FilterMsg::Edit(row, edit) => {
                let Some(condition) = state.condition_mut(row) else {
                    return Task::none();
                };
                match edit {
                    FilterRowEdit::Not(on) => condition.negate = on,
                    FilterRowEdit::Type(t) => {
                        condition.type_filter = t.clone();
                        condition.property = None;
                        condition.op = Op::Eq;
                        condition.value.clear();
                        types_changed = Some(t);
                    }
                    FilterRowEdit::Property(p) => {
                        condition.property = p;
                        condition.op = Op::Eq;
                        condition.value.clear();
                    }
                    FilterRowEdit::Op(op) => condition.op = op,
                    FilterRowEdit::Value(v) => condition.value = v,
                    FilterRowEdit::Remove => {}
                }
            }
            FilterMsg::Scope(scope) => {
                state.scope = scope;
                state.properties.clear();
            }
            // Neither changes what matches: nothing to count again.
            FilterMsg::Result(result) => {
                state.result = result;
                return Task::none();
            }
            FilterMsg::Target(target) => {
                state.target = target;
                return Task::none();
            }
            FilterMsg::SetName(name) => {
                state.set_name = name;
                return Task::none();
            }
            FilterMsg::Invert(on) => state.invert = on,
            FilterMsg::Show(on) => state.show = on,
            FilterMsg::Focus(bucket) => {
                state.focus = if state.focus == bucket { None } else { bucket };
            }
            FilterMsg::SaveAs(name) => {
                state.save_as = name;
                return Task::none();
            }
            FilterMsg::LayerName(name) => {
                state.layer_filter = Some(name);
                return Task::none();
            }
            FilterMsg::LayerParent(parent) => {
                state.layer_filter_parent = (!parent.is_empty()).then_some(parent);
                return Task::none();
            }
            FilterMsg::Open(_)
            | FilterMsg::Close
            | FilterMsg::Apply
            | FilterMsg::Saved(_)
            | FilterMsg::Save
            | FilterMsg::SaveCopy
            | FilterMsg::NewFilter
            | FilterMsg::SaveAsCommit
            | FilterMsg::DeleteSaved
            | FilterMsg::SaveLayerFilter
            | FilterMsg::ShowLayers
            | FilterMsg::PickObject
            | FilterMsg::FromLayer(_)
            | FilterMsg::Window
            | FilterMsg::Export
            | FilterMsg::Import
            | FilterMsg::ObjectsOnLayers
            | FilterMsg::SampleToggle(_)
            | FilterMsg::SampleDone => {}
            // Files only on the desktop.
            #[cfg(not(target_arch = "wasm32"))]
            FilterMsg::ExportTo(_) | FilterMsg::ImportFrom(_) | FilterMsg::ImportRead(..) => {}
        }
        if let Some(t) = types_changed {
            self.filter_load_properties(t);
        }
        self.filter_refresh_scope();
        self.filter_refresh_live();
        Task::none()
    }

    /// Window…: the open Quick Select (`qselect`) or FILTER steps aside while
    /// the objects to search in are picked.
    pub(in crate::app) fn scope_window_pick(&mut self, qselect: bool) -> Task<Message> {
        let i = self.active_tab;
        let (qselect, filter) = if qselect {
            match self.dialogs.qselect.take() {
                Some(state) => (Some(Box::new(state)), None),
                None => return Task::none(),
            }
        } else {
            match self.dialogs.filter_dialog.take() {
                Some(state) if state.layer_filter.is_none() => (None, Some(Box::new(state))),
                Some(state) => {
                    self.dialogs.filter_dialog = Some(state);
                    return Task::none();
                }
                None => return Task::none(),
            }
        };
        self.tabs[i].scene.set_filter_preview_highlights(&[]);
        // The objects picked now are the ones searched.
        self.tabs[i].scene.session.deselect_all();
        let command = ScopeWindowCommand {
            qselect,
            filter,
            tab_id: self.tabs[i].id,
            picked: false,
        };
        use crate::command::CadCommand;
        self.active_modal = None;
        self.command_line.input.clear();
        self.command_line.set_step_options(Vec::new());
        self.command_line.push_info(&command.prompt());
        self.tabs[i].scene.selection.borrow_mut().menu.close();
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::none()
    }

    /// Export: the drawing's saved filters into a file, to bring into
    /// another drawing with Import.
    #[cfg(not(target_arch = "wasm32"))]
    fn export_saved_filters(&mut self, path: &std::path::Path) {
        let i = self.active_tab;
        let filters: Vec<serde_json::Value> =
            super::saved_filters::saved_filters(&self.tabs[i].scene.session.document)
                .into_iter()
                .map(|(name, filter)| serde_json::json!({ "name": name, "filter": filter }))
                .collect();
        let text =
            serde_json::to_string_pretty(&serde_json::json!({ "version": 1, "filters": filters }))
                .unwrap_or_default();
        match std::fs::write(path, text) {
            Ok(()) => self
                .command_line
                .push_output(crate::tf!("{} saved filter(s) exported.", filters.len()).as_ref()),
            Err(why) => self
                .command_line
                .push_error(crate::tf!("Export saved filters: {}.", why).as_ref()),
        }
    }

    /// Import: saved filters from a file into the drawing, one undo step; a
    /// filter of the same name is replaced.
    /// The file is read and parsed off the UI thread; the filters are
    /// stored when the read ends ([`Self::finish_saved_filters_import`]).
    #[cfg(not(target_arch = "wasm32"))]
    fn import_saved_filters(&mut self, path: &std::path::Path) -> Task<Message> {
        self.import_saved_filters_with(path, read_saved_filters)
    }

    /// [`Self::import_saved_filters`] with the reader given, so a test can
    /// give one that panics.
    #[cfg(not(target_arch = "wasm32"))]
    fn import_saved_filters_with(
        &mut self,
        path: &std::path::Path,
        reader: SavedFiltersReader,
    ) -> Task<Message> {
        let i = self.active_tab;
        let (tab_id, generation) = (self.tabs[i].id, self.tabs[i].document_generation);
        let path = path.to_path_buf();
        self.command_line
            .push_info(&format!("Reading {}…", path.display()));
        crate::app::update::background_task(
            "FILTER",
            move || reader(&path),
            move |filters| {
                Message::FilterDialog(FilterMsg::ImportRead(tab_id, generation, filters))
            },
        )
    }

    /// Stores the saved filters of a finished Import read, one undo step;
    /// a filter of the same name is replaced. A result for a drawing that
    /// was closed, replaced or cleared is dropped.
    #[cfg(not(target_arch = "wasm32"))]
    fn finish_saved_filters_import(
        &mut self,
        tab_id: u64,
        generation: u64,
        parsed: Option<Vec<(String, Filter)>>,
    ) {
        let Some(i) = self.import_target(tab_id, generation) else {
            return;
        };
        let Some(filters) = parsed.filter(|f| !f.is_empty()) else {
            self.command_line
                .push_error(crate::t!("No saved filters found in that file.").as_ref());
            return;
        };
        let count = filters.len();
        self.edit_saved_filters(i, "FILTER IMPORT", |document| {
            for (name, filter) in &filters {
                super::saved_filters::store_saved_filter(document, name, filter);
            }
        });
        let names = self.saved_filter_names(i);
        if let Some(state) = self.dialogs.filter_dialog.as_mut() {
            state.saved = names;
        }
        self.command_line
            .push_output(crate::tf!("{} saved filter(s) imported.", count).as_ref());
    }

    /// From object: the dialog steps aside while an object is picked.
    fn filter_pick_object(&mut self) -> Task<Message> {
        let Some(state) = self
            .dialogs.filter_dialog
            .take_if(|state| state.layer_filter.is_none())
        else {
            return Task::none();
        };
        let i = self.active_tab;
        self.tabs[i].scene.set_filter_preview_highlights(&[]);
        let command = FilterSampleCommand {
            state: Some(Box::new(state)),
            tab_id: self.tabs[i].id,
        };
        use crate::command::CadCommand;
        self.command_line.input.clear();
        self.command_line.set_step_options(Vec::new());
        self.command_line.push_info(&command.prompt());
        self.tabs[i].scene.selection.borrow_mut().menu.close();
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::none()
    }

    /// The pick ended: the dialog is back, with the object's properties to
    /// tick when one was picked.
    pub(in crate::app) fn finish_filter_sample(
        &mut self,
        mut state: FilterDialogState,
        tab_id: u64,
        handle: Option<Handle>,
    ) {
        let i = self.active_tab;
        if self.tabs[i].id != tab_id {
            return;
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        if let Some(handle) = handle {
            state.sample = Some(self.sample_from_entity(i, handle));
            state.sample_base = Some(state.filter.clone());
        }
        self.dialogs.filter_dialog = Some(state);
        if handle.is_some() {
            self.filter_apply_sample();
        }
        self.filter_refresh_scope();
        self.filter_refresh_live();
    }

    /// The filter is the one from before the sample with the ticked rows
    /// added (ticking adds, unticking removes, live). False, leaving
    /// the filter as it was, when the rows cannot join it.
    fn filter_apply_sample(&mut self) -> bool {
        let Some(state) = self.dialogs.filter_dialog.as_mut() else {
            return false;
        };
        let (Some(sample), Some(base)) = (state.sample.as_ref(), state.sample_base.as_ref()) else {
            return false;
        };
        let ticked: Vec<Condition> = sample
            .rows
            .iter()
            .filter(|(_, ticked)| *ticked)
            .map(|(condition, _)| Condition::from(condition))
            .collect();
        let mut filter = base.clone();
        if !add_sample(&mut filter, ticked) {
            self.command_line.push_error(
                crate::t!(
                    "An object of another type cannot join a filter that needs all of its groups. Set the filter to \"any of these\" first."
                )
                .as_ref(),
            );
            return false;
        }
        // Over an empty filter the rows start as "all of"; a mode set since then stays.
        if is_blank(base) && state.filter != *base {
            filter.root = state.filter.root;
        }
        state.filter = filter;
        let types_now = sample_type_of(&state.filter);
        for t in types_now {
            self.filter_load_properties(Some(t));
        }
        self.filter_refresh_scope();
        self.filter_refresh_live();
        true
    }

    fn filter_open(&mut self, seed: Option<FilterSeed>) {
        let i = self.active_tab;
        self.tabs[i].scene.selection.borrow_mut().menu.close();
        let seed = seed.unwrap_or(FilterSeed {
            filter: Filter {
                root: Match::All,
                items: vec![Item::Condition(Condition::default())],
            },
            scope: QSelectScope::CurrentSpace,
            result: QSelectResult::New,
            target: QSelectTarget::Selection,
            set_name: String::new(),
            invert: false,
            show: false,
        });
        self.dialogs.filter_dialog = Some(FilterDialogState {
            filter: seed.filter,
            scope: seed.scope,
            result: seed.result,
            target: seed.target,
            set_name: seed.set_name,
            invert: seed.invert,
            show: seed.show,
            candidate_count: 0,
            live_count: 0,
            by_type: Vec::new(),
            by_layer: Vec::new(),
            focus: None,
            types: Vec::new(),
            properties: Vec::new(),
            saved: self.saved_filter_names(i),
            saved_name: None,
            saved_snapshot: None,
            save_as: None,
            layer_filter: None,
            layer_filter_from: None,
            for_command: self.selection_ui.transparent_select.clone(),
            layer_filter_parent: None,
            layer_filter_parents: Vec::new(),
            sample: None,
            sample_base: None,
            layer_reasons: Vec::new(),
            all_layers: Vec::new(),
        });
        self.reset_modal_geometry();
        self.filter_refresh_scope();
        self.filter_refresh_live();
    }

    /// FILTER over the objects with `layers` (a comma list) as its first row:
    /// the Layer manager's "Filter objects..." (#2610).
    pub(super) fn filter_open_for_layers(&mut self, layers: String) {
        self.filter_open(Some(FilterSeed {
            filter: Filter {
                root: Match::All,
                items: vec![Item::Condition(Condition {
                    property: Some("layer".into()),
                    op: Op::Eq,
                    value: layers,
                    ..Default::default()
                })],
            },
            scope: QSelectScope::CurrentSpace,
            result: QSelectResult::New,
            target: QSelectTarget::Selection,
            set_name: String::new(),
            invert: false,
            show: false,
        }));
    }

    /// The layers of every object the filter finds, as the Layer manager's
    /// "Layers of the filter result" node.
    fn filter_show_layers(&mut self) {
        let i = self.active_tab;
        let Some(state) = self.dialogs.filter_dialog.take() else {
            return;
        };
        self.reset_modal_geometry();
        self.tabs[i].scene.set_filter_preview_highlights(&[]);
        let found = self.tabs[i]
            .scene
            .filter_matches(state.scope, &state.filter, state.invert);
        let mut layers: Vec<String> = found
            .iter()
            .filter_map(|h| self.tabs[i].scene.session.document.get_entity(*h))
            .map(|e| e.common().layer.clone())
            .collect();
        layers.sort_by_key(|name| name.to_lowercase());
        layers.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let panel = &mut self.tabs[i].layers;
        panel.found_layers = layers;
        panel.view = crate::ui::window::layers::TreeNode::Found;
        panel.invert = false;
        // The way LAYERS opens it, where it was last (#2610).
        self.open_layers_pallet();
    }

    /// FILTER over the layers, for a Layer manager filter named `name`.
    pub(super) fn filter_open_layers(&mut self, name: String, filter: Filter) {
        let parents_source = self.layer_manager.layer_filters.clone();
        self.filter_open(Some(FilterSeed {
            filter,
            scope: QSelectScope::CurrentSpace,
            result: QSelectResult::New,
            target: QSelectTarget::Selection,
            set_name: String::new(),
            invert: false,
            show: false,
        }));
        if let Some(state) = self.dialogs.filter_dialog.as_mut() {
            state.layer_filter_from = Some(name.clone()).filter(|name| !name.is_empty());
            state.layer_filter = Some(name);
            // Layers, not the objects a parked command asks for.
            state.for_command = None;
            // Where it sits, and where it may go: not under itself or a filter
            // under it.
            fn find_parent(
                list: &[super::layer_filters::LayerFilter],
                parent: Option<&str>,
                name: &str,
            ) -> Option<Option<String>> {
                for f in list {
                    if f.name.eq_ignore_ascii_case(name) {
                        return Some(parent.map(str::to_owned));
                    }
                    if let Some(found) = find_parent(&f.children, Some(&f.name), name) {
                        return Some(found);
                    }
                }
                None
            }
            fn names(
                list: &[super::layer_filters::LayerFilter],
                skip: &str,
                out: &mut Vec<String>,
            ) {
                for f in list {
                    if !skip.is_empty() && f.name.eq_ignore_ascii_case(skip) {
                        continue;
                    }
                    out.push(f.name.clone());
                    names(&f.children, skip, out);
                }
            }
            let current = state.layer_filter.clone().unwrap_or_default();
            state.layer_filter_parent = find_parent(&parents_source, None, &current).flatten();
            let mut options = Vec::new();
            names(&parents_source, &current, &mut options);
            state.layer_filter_parents = options;
            // Layers have no type: a blank row reads the name, any name
            // until a value is typed, so it still finds every layer.
            for item in &mut state.filter.items {
                if let Item::Condition(c) = item {
                    if c.property.is_none() && c.type_filter.is_none() {
                        c.property = Some("name".into());
                        if c.value.is_empty() {
                            c.op = Op::Any;
                        }
                    }
                }
            }
        }
        self.filter_refresh_scope();
        self.filter_refresh_live();
    }

    /// The layer properties the editor offers, for the layer mode.
    fn layer_filter_properties(&self) -> Vec<QSelectPropertyChoice> {
        use super::QSelectValueEditor as Editor;
        let i = self.active_tab;
        let mut linetypes = vec!["Continuous".to_string()];
        linetypes.extend(
            self.tabs[i]
                .scene
                .session.document
                .line_types
                .iter()
                .map(|lt| lt.name.clone())
                .filter(|name| {
                    // A layer's linetype is never ByLayer / ByBlock.
                    !["Continuous", "ByLayer", "ByBlock"]
                        .iter()
                        .any(|n| name.eq_ignore_ascii_case(n))
                }),
        );
        let yes_no = || Editor::Choice(vec!["1".into(), "0".into()]);
        let choice = |field: &str, label: Cow<'static, str>, editor| QSelectPropertyChoice {
            field: field.into(),
            label: label.into_owned(),
            editor,
        };
        vec![
            choice("name", crate::t!("Name"), Editor::Text),
            choice("description", crate::t!("Description"), Editor::Text),
            choice("color", crate::t!("Color"), Editor::Number),
            choice("linetype", crate::t!("Linetype"), Editor::Choice(linetypes)),
            choice("on", crate::t!("On"), yes_no()),
            choice("frozen", crate::t!("Freeze"), yes_no()),
            choice("locked", crate::t!("Lock"), yes_no()),
            choice("plot", crate::t!("Plot"), yes_no()),
            choice("xref", crate::t!("Xref-dependent"), yes_no()),
        ]
    }

    /// From layer: the layer's properties as rows to tick, its name and
    /// colour ticked (#2610 spec LM-22).
    fn filter_sample_layer(&mut self, name: &str) {
        use crate::filter::PropertySource;
        let i = self.active_tab;
        let Some(layer) = self.tabs[i]
            .scene
            .session.document
            .layers
            .iter()
            .find(|l| l.name.eq_ignore_ascii_case(name))
            .cloned()
        else {
            return;
        };
        let source = super::layer_filters::LayerProperties;
        let rows = self
            .layer_filter_properties()
            .into_iter()
            .filter_map(|property| {
                let value = source.value(&layer, &property.field)?;
                let ticked = matches!(property.field.as_str(), "name" | "color");
                Some((
                    super::QSelectCondition {
                        type_filter: None,
                        property: Some(property),
                        operator: super::QSelectOp::Eq,
                        value,
                    },
                    ticked,
                ))
            })
            .collect();
        if let Some(state) = self.dialogs.filter_dialog.as_mut() {
            state.sample = Some(super::QSelectSample {
                type_name: layer.name.clone(),
                rows,
            });
            state.sample_base = Some(state.filter.clone());
        }
    }

    /// Keep the edited filter as a LAYERFILTER filter and show it in the
    /// Layer manager's tree.
    fn save_layer_filter(&mut self) {
        let i = self.active_tab;
        self.load_layer_filters(i);
        let Some(state) = self.dialogs.filter_dialog.as_ref() else {
            return;
        };
        let Some(name) = state
            .layer_filter
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
        else {
            return;
        };
        let conditions = Some(state.filter.clone());
        let from = state.layer_filter_from.clone();
        let matches = state.live_count;
        let parent = state.layer_filter_parent.clone();
        fn take(
            list: &mut Vec<super::layer_filters::LayerFilter>,
            name: &str,
        ) -> Option<super::layer_filters::LayerFilter> {
            if let Some(at) = list.iter().position(|f| f.name.eq_ignore_ascii_case(name)) {
                return Some(list.remove(at));
            }
            list.iter_mut().find_map(|f| take(&mut f.children, name))
        }
        fn under<'a>(
            list: &'a mut [super::layer_filters::LayerFilter],
            name: &str,
        ) -> Option<&'a mut Vec<super::layer_filters::LayerFilter>> {
            for f in list.iter_mut() {
                if f.name.eq_ignore_ascii_case(name) {
                    return Some(&mut f.children);
                }
                if let Some(found) = under(&mut f.children, name) {
                    return Some(found);
                }
            }
            None
        }
        // A renamed filter replaces the one it was, keeping its nested
        // filters; another filter of the new name gives way.
        let mut filter = from
            .as_deref()
            .and_then(|from| take(&mut self.layer_manager.layer_filters, from))
            .unwrap_or_default();
        if let Some(other) = take(&mut self.layer_manager.layer_filters, &name) {
            if filter.name.is_empty() {
                filter = other;
            }
        }
        filter.name = name.clone();
        filter.conditions = conditions;
        filter.pattern.clear();
        filter.predicates.clear();
        match parent
            .as_deref()
            .and_then(|p| under(&mut self.layer_manager.layer_filters, p))
        {
            Some(children) => children.push(filter),
            None => self.layer_manager.layer_filters.push(filter),
        }
        self.persist_layer_filters(i, "LAYERFILTER");
        self.dialogs.filter_dialog = None;
        self.reset_modal_geometry();
        self.command_line.push_output(
            crate::tf!(
                "LAYERFILTER: '{}' saved ({} layer(s) match).",
                name,
                matches
            )
            .as_ref(),
        );
        self.refresh_layer_counts();
        self.tabs[i].layers.view = crate::ui::window::layers::TreeNode::Filter(name);
    }

    /// The scope's types and counts, and the properties of every type a row
    /// uses.
    fn filter_refresh_scope(&mut self) {
        let i = self.active_tab;
        let Some(state) = self.dialogs.filter_dialog.as_ref() else {
            return;
        };
        if state.layer_filter.is_some() {
            let properties = self.layer_filter_properties();
            let count = self.tabs[i].scene.session.document.layers.iter().count();
            if let Some(state) = self.dialogs.filter_dialog.as_mut() {
                state.types.clear();
                state.properties = vec![(None, properties)];
                state.candidate_count = count;
            }
            return;
        }
        let scope = state.scope;
        let mut wanted: Vec<Option<String>> = vec![None];
        for item in &state.filter.items {
            let conditions = match item {
                Item::Condition(c) => std::slice::from_ref(c),
                Item::Group(group) => group.conditions.as_slice(),
            };
            for c in conditions {
                if !wanted.contains(&c.type_filter) {
                    wanted.push(c.type_filter.clone());
                }
            }
        }
        let missing: Vec<Option<String>> = wanted
            .into_iter()
            .filter(|t| !state.properties.iter().any(|(have, _)| have == t))
            .collect();
        let types = self.tabs[i].scene.qselect_type_counts(scope);
        let count = self.tabs[i].scene.qselect_candidate_count(scope);
        if let Some(state) = self.dialogs.filter_dialog.as_mut() {
            state.types = types;
            state.candidate_count = count;
        }
        for t in missing {
            self.filter_load_properties(t);
        }
    }

    fn filter_load_properties(&mut self, type_name: Option<String>) {
        if self
            .dialogs.filter_dialog
            .as_ref()
            .is_some_and(|state| state.layer_filter.is_some())
        {
            return;
        }
        let i = self.active_tab;
        let Some(scope) = self.dialogs.filter_dialog.as_ref().map(|s| s.scope) else {
            return;
        };
        let list = self.tabs[i]
            .scene
            .qselect_properties(type_name.as_deref(), scope)
            .into_iter()
            .filter(|p| p.field != "handle")
            .collect();
        if let Some(state) = self.dialogs.filter_dialog.as_mut() {
            state.properties.retain(|(t, _)| *t != type_name);
            state.properties.push((type_name, list));
        }
    }

    /// Count what the filter finds, by type and by layer, and highlight it
    /// (or only the focused line of it) when Show is on.
    pub(super) fn filter_refresh_live(&mut self) {
        let i = self.active_tab;
        let Some(state) = self.dialogs.filter_dialog.as_ref() else {
            self.tabs[i].scene.set_filter_preview_highlights(&[]);
            return;
        };
        if state.layer_filter.is_some() {
            // The layers the filter takes, with their object counts.
            let source = super::layer_filters::LayerProperties;
            let counts = &self.tabs[i].layers.counts;
            let layers: Vec<(String, usize)> = self.tabs[i]
                .scene
                .session.document
                .layers
                .iter()
                .filter(|layer| !layer.name.starts_with('*'))
                .filter(|layer| state.filter.matches(&source, *layer) != state.invert)
                .map(|layer| {
                    let objects = counts
                        .get(&layer.name.to_lowercase())
                        .map_or(0, |(n, _)| *n);
                    (layer.name.clone(), objects)
                })
                .collect();
            let all_layers: Vec<String> = self.tabs[i]
                .scene
                .session.document
                .layers
                .iter()
                .filter(|layer| !layer.name.starts_with('*'))
                .map(|layer| layer.name.clone())
                .collect();
            // Why each one is in: the first condition that is not the name,
            // as "Plot: No" (mockup), else its object count.
            let reason_field = state.filter.items.iter().find_map(|item| match item {
                Item::Condition(c) => c.property.clone().filter(|p| p != "name"),
                Item::Group(g) => g
                    .conditions
                    .iter()
                    .find_map(|c| c.property.clone().filter(|p| p != "name")),
            });
            let label = reason_field.as_ref().and_then(|field| {
                state
                    .properties_for(None)
                    .iter()
                    .find(|p| &p.field == field)
                    .map(|p| p.label.clone())
            });
            let reasons: Vec<String> = layers
                .iter()
                .map(|(name, objects)| {
                    let layer = self.tabs[i].scene.session.document.layers.get(name);
                    match (&reason_field, &label, layer) {
                        (Some(field), Some(label), Some(layer)) => {
                            use crate::filter::PropertySource;
                            let value = source.value(layer, field).unwrap_or_default();
                            let value = match value.as_str() {
                                "1" if field != "color" => crate::t!("Yes").into_owned(),
                                "0" if field != "color" => crate::t!("No").into_owned(),
                                _ => value,
                            };
                            format!("{label}: {value}")
                        }
                        _ => crate::tf!("{} objects", objects).into_owned(),
                    }
                })
                .collect();
            self.tabs[i].scene.set_filter_preview_highlights(&[]);
            if let Some(state) = self.dialogs.filter_dialog.as_mut() {
                state.live_count = layers.len();
                state.by_type.clear();
                state.by_layer = layers;
                state.layer_reasons = reasons;
                state.all_layers = all_layers;
            }
            return;
        }
        let matches = self.tabs[i]
            .scene
            .filter_matches(state.scope, &state.filter, state.invert);
        let scene = &self.tabs[i].scene;
        let mut by_type = std::collections::BTreeMap::<String, usize>::new();
        let mut by_layer = std::collections::BTreeMap::<String, usize>::new();
        let mut focused: Vec<Handle> = Vec::new();
        for h in &matches {
            let Some(entity) = scene.session.document.get_entity(*h) else {
                continue;
            };
            let type_name = crate::entities::traits::entity_type_name(entity).to_string();
            let layer = entity.common().layer.clone();
            let in_focus = match &state.focus {
                None => true,
                Some(FilterBucket::Type(t)) => *t == type_name,
                Some(FilterBucket::Layer(l)) => l.eq_ignore_ascii_case(&layer),
            };
            if in_focus {
                focused.push(*h);
            }
            *by_type.entry(type_name).or_default() += 1;
            *by_layer.entry(layer).or_default() += 1;
        }
        let top = |counts: std::collections::BTreeMap<String, usize>| {
            let mut lines: Vec<(String, usize)> = counts.into_iter().collect();
            lines.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            lines.truncate(RESULT_LINES);
            lines
        };
        let show = state.show;
        let highlight = if show { focused } else { Vec::new() };
        self.tabs[i].scene.set_filter_preview_highlights(&highlight);
        if let Some(state) = self.dialogs.filter_dialog.as_mut() {
            state.live_count = matches.len();
            state.by_type = top(by_type);
            state.by_layer = top(by_layer);
        }
    }

    /// Save the dialog's filter in the drawing as `name` (one undo step) and
    /// say where it went, without a popup.
    fn filter_save(&mut self, name: String) {
        let i = self.active_tab;
        let Some(filter) = self
            .dialogs.filter_dialog
            .as_ref()
            .map(|state| state.filter.clone())
        else {
            return;
        };
        self.edit_saved_filters(i, "FILTER SAVE", |document| {
            super::saved_filters::store_saved_filter(document, &name, &filter);
        });
        self.command_line
            .push_info(crate::tf!("Filter \"{name}\" saved in this drawing.").as_ref());
        let saved = self.saved_filter_names(i);
        if let Some(state) = self.dialogs.filter_dialog.as_mut() {
            state.saved = saved;
            state.saved_name = Some(name);
            state.saved_snapshot = Some(filter);
            state.save_as = None;
        }
    }

    fn filter_apply(&mut self) -> Task<Message> {
        let Some(state) = self
            .dialogs.filter_dialog
            .as_ref()
            .filter(|state| state.problem().is_none())
        else {
            return Task::none();
        };
        let i = self.active_tab;
        let to_set = state.target == QSelectTarget::Set
            && state.layer_filter.is_none()
            && self.selection_ui.transparent_select.is_none()
            && !self.block_dialog_waits();
        if to_set
            && self
                .set_target_problem_in(i, state.target, state.result, &state.set_name)
                .is_some()
        {
            return Task::none();
        }
        let Some(state) = self.dialogs.filter_dialog.take() else {
            return Task::none();
        };
        self.tabs[i].scene.set_filter_preview_highlights(&[]);
        self.reset_modal_geometry();
        let found = self.tabs[i]
            .scene
            .filter_matches(state.scope, &state.filter, state.invert);
        if to_set {
            return self.send_matches_to_set(state.result, &state.set_name, &found);
        }
        let selected = self.tabs[i].scene.apply_found(found, state.result);
        if self.selection_ui.transparent_select.is_some() {
            return self.finish_transparent_select(Some(selected));
        }
        self.command_line
            .push_output(crate::tf!("FILTER: {} object(s) selected.", selected).as_ref());
        self.refresh_properties();
        if self.return_to_block_dialog(true) {
            return Task::none();
        }
        self.unfocus_widgets()
    }

    /// The Block Definition or Write Block dialog waits for what Quick
    /// Select or FILTER selects.
    pub(super) fn block_dialog_waits(&self) -> bool {
        self.block_dialogs.block_definition.is_some() || self.dialogs.wblock.is_some()
    }

    /// The Block Definition or Write Block dialog Quick Select or FILTER
    /// was opened from comes back; with `take_selection` it takes the
    /// selection they made. False when neither waits.
    pub(super) fn return_to_block_dialog(&mut self, take_selection: bool) -> bool {
        let i = self.active_tab;
        let selected = || -> Vec<Handle> {
            self.tabs[i]
                .scene
                .selected_entities()
                .into_iter()
                .map(|(h, _)| h)
                .collect()
        };
        if self.block_dialogs.block_definition.is_some() {
            if take_selection {
                let handles = selected();
                if let Some(block_def) = self.block_dialogs.block_definition.as_mut() {
                    block_def.selected_handles = handles;
                    block_def.error_message = None;
                }
                self.refresh_block_definition_preview();
            }
            self.active_modal = Some(super::ModalKind::BlockDefinition);
            return true;
        }
        if self.dialogs.wblock.is_some() {
            if take_selection {
                let handles = selected();
                if let Some(wblock) = self.dialogs.wblock.as_mut() {
                    wblock.selected_handles = handles;
                    wblock.error_message = None;
                }
            }
            self.active_modal = Some(super::ModalKind::WriteBlock);
            return true;
        }
        false
    }

    /// 'FILTER / 'QSELECT: open the dialog for the command asking for
    /// objects, parked until the dialog closes. Anywhere else it says why
    /// not.
    pub(super) fn start_transparent_select(&mut self, i: usize, cmd: &str) -> Task<Message> {
        if self.tabs[i].suspended_cmd.is_some() {
            self.command_line.push_error(
                crate::tf!("'{} cannot run while another command is waiting.", cmd).as_ref(),
            );
            return Task::none();
        }
        let asking = self.tabs[i]
            .active_cmd
            .as_ref()
            .filter(|running| running.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()))
            .map(|running| {
                // The name the user knows is the one its prompt starts with
                // ("ERASE  Select objects:"); a shared picker's own name is
                // only SELECT.
                running
                    .prompt()
                    .split_whitespace()
                    .next()
                    .filter(|word| word.chars().all(|c| c.is_ascii_uppercase() || c == '-'))
                    .map_or_else(|| running.name().to_string(), str::to_owned)
            });
        let Some(asking) = asking else {
            self.command_line.push_error(
                crate::tf!("'{} works only while a command asks for objects.", cmd).as_ref(),
            );
            return Task::none();
        };
        self.tabs[i].suspended_cmd = self.tabs[i].active_cmd.take();
        self.tabs[i].transparent_resume = true;
        self.tabs[i].scene.clear_preview_wire();
        self.selection_ui.transparent_select = Some(asking);
        if cmd == "FILTER" {
            self.filter_open(None);
            Task::none()
        } else {
            self.on_qselect_open()
        }
    }

    /// The dialog closed: the parked command comes back and, after Select,
    /// takes the selection it now has; after Cancel it goes on as it was.
    pub(super) fn finish_transparent_select(&mut self, found: Option<usize>) -> Task<Message> {
        let i = self.active_tab;
        self.selection_ui.transparent_select = None;
        self.resume_transparent_parent(i);
        let Some(found) = found else {
            return Task::none();
        };
        self.command_line
            .push_output(crate::tf!("{} found", found).as_ref());
        let selected: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.feed_command(crate::command::StepInput::SelectionComplete(selected))
    }

    /// Quick Select's "Advanced…": FILTER with the same conditions (one
    /// group per object type, as Quick Select reads them), scope and result.
    pub(super) fn qselect_advanced(&mut self) -> Task<Message> {
        let Some(state) = self.dialogs.qselect.take() else {
            return Task::none();
        };
        self.tabs[self.active_tab]
            .scene
            .set_filter_preview_highlights(&[]);
        self.dialogs.qselect_settings = Some((&state).into());
        let conditions = state.effective_conditions().unwrap_or_default();
        let mut filter = crate::filter::qselect::filter_from_conditions(&conditions);
        if filter.items.is_empty() {
            filter.items.push(Item::Condition(Condition::default()));
        }
        self.filter_open(Some(FilterSeed {
            filter,
            scope: state.scope,
            result: state.result,
            target: state.target,
            set_name: state.set_name.clone(),
            invert: matches!(state.mode, super::QSelectMode::Exclude),
            show: state.show,
        }));
        Task::none()
    }
}

#[cfg(test)]
mod tests;

// ── View ─────────────────────────────────────────────────────────────────────

mod view;

impl OpenCADStudio {
    /// The FILTER dialog's content in its tool window (it floats: the
    /// drawing and the Layer Manager stay usable behind it).
    pub(super) fn filter_tool_content<'a>(
        &self,
        state: &'a FilterDialogState,
        extra: iced::Vector,
    ) -> iced::Element<'a, Message> {
        // A layer filter edits the Layer manager's filter: no target.
        let set_target = state
            .layer_filter
            .is_none()
            .then(|| self.set_target_row(state.target, state.result, &state.set_name))
            .flatten();
        crate::ui::modal::intrinsic(
            view::content(
                state,
                set_target.as_ref(),
                crate::ui::modal::ModalSizing::INTRINSIC,
            ),
            view::content(
                state,
                set_target.as_ref(),
                crate::ui::modal::ModalSizing::FILL,
            ),
            iced::Size::new(1000.0, f32::INFINITY),
            extra,
        )
    }

    /// The FILTER window's title: what it filters and who it works for.
    pub(super) fn filter_tool_title(&self) -> String {
        match self.dialogs.filter_dialog.as_ref() {
            Some(state) => match (&state.layer_filter, &state.for_command) {
                (Some(_), _) => crate::t!("Layer Filter").into_owned(),
                // Who it works for (#2611 mockup, Transparent).
                (None, Some(command)) => crate::tf!("Filter · for {}", command).to_string(),
                (None, None) => crate::t!("Filter").into_owned(),
            },
            None => crate::t!("Filter").into_owned(),
        }
    }
}
