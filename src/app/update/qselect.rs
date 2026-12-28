//! Quick Select: the dialog's messages, and read-only object sampling for the selection filter.

use crate::app::{QSelectMode, QSelectParts, QSelectScope};
use crate::app::{OpenCADStudio, QSelectCondition, QSelectState};
use crate::command::{CadCommand, CmdResult};
use document::Handle;
use glam::DVec3;
use iced::Task;
pub use crate::ui::messages::QSelectMsg;
use super::*;

/// The command owns the suspended dialog, so Escape can restore the exact
/// draft, committed conditions, scope and result mode without global pick state.
struct QSelectSampleCommand {
    state: Option<Box<QSelectState>>,
    tab_id: u64,
}

impl QSelectSampleCommand {
    fn finish(&mut self, handle: Option<Handle>) -> CmdResult {
        match self.state.take() {
            Some(state) => CmdResult::Request(HostRequest::QSelectSample {
                state,
                tab_id: self.tab_id,
                handle,
            }),
            None => CmdResult::Cancel,
        }
    }
}

impl CadCommand for QSelectSampleCommand {
    fn name(&self) -> &'static str {
        "FILTER"
    }

    fn prompt(&self) -> String {
        format!("FILTER  {}", crate::t!("Select object:"))
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, _point: DVec3) -> CmdResult {
        if handle.is_null() {
            CmdResult::NeedPoint
        } else {
            self.finish(Some(handle))
        }
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> CmdResult {
        self.finish(None)
    }
    fn on_escape(&mut self) -> CmdResult {
        self.finish(None)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }
}

impl crate::command::EntityPickOptions for QSelectSampleCommand {
    fn entity_pick_includes_fills(&self) -> bool {
        true
    }
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
}

fn append_unique_conditions(target: &mut Vec<QSelectCondition>, incoming: Vec<QSelectCondition>) {
    for condition in incoming {
        let duplicate = target.iter().any(|existing| {
            existing.type_filter == condition.type_filter
                && existing.property == condition.property
                && existing.operator == condition.operator
                && existing.value.eq_ignore_ascii_case(&condition.value)
        });
        if !duplicate {
            target.push(condition);
        }
    }
}

#[derive(PartialEq, Eq)]
struct QSelectQuery {
    tab: u64,
    geometry: u64,
    block: Handle,
    membership: Option<u64>,
    scope: QSelectScope,
    conditions: Vec<QSelectCondition>,
    mode: QSelectMode,
}

pub(in crate::app) struct QSelectLive {
    query: QSelectQuery,
    handles: std::sync::Arc<Vec<Handle>>,
    by_type: Vec<(String, usize)>,
}

impl OpenCADStudio {
    pub(super) fn on_qselect_pick_object(&mut self) -> Task<crate::app::Message> {
        // Finish or cancel a condition edit first. Sampling only appends rows.
        if self
            .dialogs.qselect
            .as_ref()
            .is_none_or(|state| state.editing_condition.is_some())
        {
            return Task::none();
        }
        let state = self.dialogs.qselect.take().expect("checked open filter");
        // Keep a recoverable copy if another command or a document switch
        // interrupts picking instead of ending it through Enter/Escape.
        self.dialogs.qselect_settings = Some((&state).into());
        let i = self.active_tab;
        let command = QSelectSampleCommand {
            state: Some(Box::new(state)),
            tab_id: self.tabs[i].id,
        };
        self.active_modal = None;
        self.command_line.input.clear();
        self.command_line.set_step_options(Vec::new());
        self.command_line.push_info(&command.prompt());
        self.tabs[i].scene.selection.borrow_mut().menu.close();
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::none()
    }

    /// The picked object's properties, offered ticked or not; only what
    /// describes it, not where it sits, is ticked (#2611). Quick Select and
    /// FILTER's From object share it.
    pub(in crate::app) fn sample_from_entity(
        &self,
        i: usize,
        handle: Handle,
    ) -> crate::app::QSelectSample {
        let conditions = self.tabs[i].scene.qselect_conditions_from_entity(handle);
        let type_name = conditions
            .first()
            .and_then(|condition| condition.type_filter.clone())
            .unwrap_or_default();
        let rows = conditions
            .into_iter()
            .map(|condition| {
                let ticked = condition
                    .property
                    .as_ref()
                    .is_none_or(|property| SAMPLE_TICKED_FIELDS.contains(&property.field.as_str()));
                (condition, ticked)
            })
            .collect();
        crate::app::QSelectSample { type_name, rows }
    }

    pub(in crate::app) fn finish_qselect_sample(
        &mut self,
        mut state: QSelectState,
        tab_id: u64,
        handle: Option<Handle>,
    ) {
        let i = self.active_tab;
        // A handle is only meaningful in its original document.
        if self.tabs[i].id != tab_id {
            return;
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        if let Some(handle) = handle {
            state.sample = Some(self.sample_from_entity(i, handle));
            state.error = None;
        }
        self.dialogs.qselect = Some(state);
        self.qselect_refresh_live();
    }

    /// Add the picked object's ticked properties as conditions.
    pub(super) fn on_qselect_sample_add(&mut self) {
        if let Some(state) = self.dialogs.qselect.as_mut() {
            if let Some(sample) = state.sample.take() {
                let ticked = sample
                    .rows
                    .into_iter()
                    .filter_map(|(condition, ticked)| ticked.then_some(condition))
                    .collect();
                append_unique_conditions(&mut state.conditions, ticked);
            }
        }
        self.qselect_refresh_live();
    }

    pub(in crate::app) fn qselect_cached_matches(
        &mut self,
        scope: QSelectScope,
        conditions: Vec<QSelectCondition>,
        mode: QSelectMode,
    ) -> std::sync::Arc<Vec<Handle>> {
        let tab = &self.tabs[self.active_tab];
        let scene = &tab.scene;
        let query = QSelectQuery {
            tab: tab.id,
            geometry: scene.epochs.document_epoch(),
            block: scene.interaction_block_handle(),
            membership: (scope == QSelectScope::CurrentSelection)
                .then_some(scene.session.selection_set.membership_generation),
            scope,
            conditions,
            mode,
        };
        if let Some(live) = &self.dialogs.qselect_live {
            if live.query == query {
                return std::sync::Arc::clone(&live.handles);
            }
        }
        let handles = std::sync::Arc::new(scene.qselect_matches(scope, &query.conditions, mode));
        let mut by_type = std::collections::BTreeMap::<&str, usize>::new();
        for &handle in handles.iter() {
            if let Some(entity) = scene.session.document.get_entity(handle) {
                *by_type.entry(crate::entities::traits::entity_type_name(entity)).or_default() += 1;
            }
        }
        let mut by_type: Vec<_> = by_type.into_iter().map(|(name, count)| (name.to_owned(), count)).collect();
        by_type.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        self.dialogs.qselect_live = Some(QSelectLive {
            query,
            handles: std::sync::Arc::clone(&handles),
            by_type,
        });
        handles
    }

    /// The objects found become, join or leave the selection, whole or by
    /// their `parts`; how many objects or parts are selected then.
    pub(in crate::app) fn select_found(
        &mut self,
        i: usize,
        found: Vec<Handle>,
        result: crate::app::QSelectResult,
        parts: QSelectParts,
    ) -> usize {
        use crate::app::QSelectResult;
        use crate::scene::SubModes;
        let modes = SubModes(match parts {
            QSelectParts::Objects => return self.tabs[i].scene.apply_found(found, result),
            QSelectParts::Vertices => SubModes::VERTICES,
            QSelectParts::Edges => SubModes::EDGES,
            QSelectParts::Faces => SubModes::FACES,
        });
        let scene = &mut self.tabs[i].scene;
        if result == QSelectResult::New {
            scene.session.deselect_all();
        }
        for handle in found {
            if scene.is_layer_locked(handle) {
                continue;
            }
            let keys = scene.sub_parts_of(handle, modes);
            if result == QSelectResult::Remove {
                scene.drop_subs(handle, &keys);
            } else {
                scene.pick_subs(handle, &keys, true);
            }
        }
        let handles = scene.selected_handles_in_order();
        let picked = scene.sub_measure(&handles);
        picked.vertices + picked.segments + picked.edges + picked.faces
    }

    /// Count (and, with Show on, highlight) what the conditions find now.
    pub(in crate::app) fn qselect_refresh_live(&mut self) {
        self.dialogs.qselect_input_pending = false;
        let i = self.active_tab;
        let Some(state) = self.dialogs.qselect.as_ref() else {
            self.qselect_clear_preview();
            return;
        };
        let (scope, mode, show) = (state.scope, state.mode, state.show);
        let (matches, by_type) = if let Some(conditions) = state.effective_conditions() {
            let matches = self.qselect_cached_matches(scope, conditions, mode);
            let by_type = self.dialogs.qselect_live.as_ref().map_or_else(Vec::new, |live| live.by_type.clone());
            (matches, by_type)
        } else {
            (std::sync::Arc::new(Vec::new()), Vec::new())
        };
        self.tabs[i].scene.set_filter_preview_highlights(if show { matches.as_slice() } else { &[] });
        if let Some(state) = self.dialogs.qselect.as_mut() {
            state.live_count = matches.len();
            state.live_by_type = by_type;
        }
    }

    pub(in crate::app) fn on_qselect_input_tick(&mut self) -> Task<crate::app::Message> {
        if self.dialogs.qselect_input_pending {
            self.qselect_refresh_live();
        }
        Task::none()
    }

    /// The values the chosen property takes in the scope, for the value list
    /// and its shortcuts. Typing a value doesn't change them.
    pub(in crate::app) fn qselect_refresh_values(&mut self) {
        let i = self.active_tab;
        let Some(state) = self.dialogs.qselect.as_ref() else {
            return;
        };
        let values = match &state.property {
            Some(property) => self.tabs[i].scene.qselect_value_counts(
                state.scope,
                state.type_filter.as_deref(),
                &property.field,
                QSELECT_VALUE_LIMIT,
            ),
            None => Vec::new(),
        };
        if let Some(state) = self.dialogs.qselect.as_mut() {
            state.value_counts = values;
        }
    }

    /// The dialog goes away: its highlight goes with it.
    pub(in crate::app) fn qselect_clear_preview(&mut self) {
        self.dialogs.qselect_input_pending = false;
        self.dialogs.qselect_live = None;
        let i = self.active_tab;
        self.tabs[i].scene.set_filter_preview_highlights(&[]);
    }
}

/// Properties of a picked object ticked by default: what it is and how it
/// looks, not its geometry.
use crate::app::SAMPLE_TICKED_FIELDS;
use crate::command::result::HostRequest;

/// How many distinct values the value list offers.
const QSELECT_VALUE_LIMIT: usize = 50;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{QSelectMode, QSelectOp, QSelectScope};

    fn state() -> QSelectState {
        QSelectState {
            conditions: Vec::new(),
            editing_condition: None,
            scope: QSelectScope::CurrentSelection,
            available_types: Vec::new(),
            available_properties: Vec::new(),
            candidate_count: 2,
            type_filter: Some("Line".into()),
            property: None,
            operator: QSelectOp::Eq,
            value: "unfinished draft".into(),
            mode: QSelectMode::Exclude,
            result: crate::app::QSelectResult::New,
            parts: Default::default(),
            target: Default::default(),
            set_name: String::new(),
            error: None,
            live_count: 0,
            live_by_type: Vec::new(),
            show: false,
            value_counts: Vec::new(),
            sample: None,
        }
    }

    #[test]
    fn escape_restores_draft_and_scope_without_a_sample() {
        let mut command = QSelectSampleCommand {
            state: Some(Box::new(state())),
            tab_id: 17,
        };
        let CmdResult::Request(HostRequest::QSelectSample {
            state,
            tab_id,
            handle,
        }) = command.on_escape()
        else {
            panic!("Escape must restore the filter");
        };
        assert_eq!(tab_id, 17);
        assert!(handle.is_none());
        assert_eq!(state.value, "unfinished draft");
        assert!(matches!(state.scope, QSelectScope::CurrentSelection));
        assert!(matches!(state.mode, QSelectMode::Exclude));
    }

    #[test]
    fn empty_click_keeps_picker_active_and_enter_restores_dialog() {
        let mut command = QSelectSampleCommand {
            state: Some(Box::new(state())),
            tab_id: 17,
        };
        assert!(matches!(
            command.on_entity_pick(Handle::NULL, DVec3::ZERO),
            CmdResult::NeedPoint
        ));
        assert!(matches!(
            command.on_enter(),
            CmdResult::Request(HostRequest::QSelectSample { handle: None, .. })
        ));
    }

    #[test]
    fn repeated_sampling_preserves_existing_conditions_without_duplicates() {
        let condition = state().draft_condition();
        let mut conditions = vec![condition.clone()];
        append_unique_conditions(&mut conditions, vec![condition.clone(), condition]);
        assert_eq!(conditions.len(), 1);
        assert_eq!(conditions[0].value, "unfinished draft");
    }

    #[test]
    fn sample_round_trip_keeps_selection_and_dialog_geometry() {
        use document::entities::Line;
        use document::types::Vector3;
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let first = app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            )));
        let sample = app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(20.0, 0.0, 0.0),
            )));
        app.tabs[i].scene.select_entity(first, false);
        let selection = app.tabs[i].scene.session.selection_set.selected.clone();
        let dirty = app.tabs[i].dirty;
        app.dialogs.qselect = Some(state());
        app.modal_frame.modal_offset = iced::Vector::new(10.0, 20.0);
        app.modal_frame.modal_resize = iced::Vector::new(30.0, 40.0);

        let _ = app.on_qselect_pick_object();
        assert!(app.dialogs.qselect.is_none());
        let result = app.tabs[i]
            .active_cmd
            .as_mut()
            .unwrap()
            .on_entity_pick(sample, DVec3::ZERO);
        let _ = app.apply_cmd_result(result);
        let restored = app.dialogs.qselect.as_ref().unwrap();
        // The picked object's properties wait to be ticked; only the type,
        // layer, colour and linetype rows start ticked.
        let sample = restored
            .sample
            .as_ref()
            .expect("the pick offers its properties");
        assert_eq!(sample.type_name, "Line");
        assert!(sample.rows.iter().all(|(condition, ticked)| {
            *ticked
                == condition
                    .property
                    .as_ref()
                    .is_none_or(|p| super::SAMPLE_TICKED_FIELDS.contains(&p.field.as_str()))
        }));
        assert!(
            restored.conditions.is_empty(),
            "nothing is added before the ticks"
        );
        assert_eq!(restored.value, "unfinished draft");
        assert!(matches!(restored.scope, QSelectScope::CurrentSelection));
        assert_eq!(app.tabs[i].scene.session.selection_set.selected, selection);
        assert_eq!(app.tabs[i].dirty, dirty);
        assert_eq!(app.modal_frame.modal_offset, iced::Vector::new(10.0, 20.0));
        assert_eq!(app.modal_frame.modal_resize, iced::Vector::new(30.0, 40.0));
        assert!(app.tabs[i].active_cmd.is_none());

        app.dialogs.qselect.as_mut().unwrap().mode = QSelectMode::Include;
        app.on_qselect_sample_add();
        let restored = app.dialogs.qselect.as_ref().unwrap();
        assert_eq!(
            restored.conditions.len(),
            1 + super::SAMPLE_TICKED_FIELDS.len(),
            "the type and the ticked rows"
        );
        // Geometry isn't ticked, so the selected line (the scope here) matches
        // the sample although it is shorter.
        assert_eq!(restored.live_count, 1);
        let count = restored.conditions.len();
        let _ = app.on_qselect_pick_object();
        let result = app.tabs[i].active_cmd.as_mut().unwrap().on_escape();
        let _ = app.apply_cmd_result(result);
        assert_eq!(app.dialogs.qselect.as_ref().unwrap().conditions.len(), count);
        assert_eq!(app.tabs[i].scene.session.selection_set.selected, selection);
    }

    /// #2611: the dialog counts what it finds as it is edited, highlights it
    /// on request without touching the selection, and Select adds or removes.
    #[test]
    fn live_count_show_and_result_modes() {
        use crate::app::{Message, QSelectResult};
        use document::entities::{Circle, Line};
        use document::types::Vector3;
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let line = |app: &mut OpenCADStudio| {
            app.tabs[i]
                .scene
                .add_entity(document::EntityType::Line(Line::from_points(
                    Vector3::ZERO,
                    Vector3::new(10.0, 0.0, 0.0),
                )))
        };
        let first = line(&mut app);
        let second = line(&mut app);
        let circle = app.tabs[i]
            .scene
            .add_entity(document::EntityType::Circle(Circle::new()));
        app.tabs[i].scene.select_entity(circle, false);

        let _ = app.update(Message::QSelect(QSelectMsg::Open));
        let _ = app.update(Message::QSelect(QSelectMsg::SetScope(QSelectScope::CurrentSpace)));
        let _ = app.update(Message::QSelect(QSelectMsg::SetType(Some("Line".into()))));
        let state = app.dialogs.qselect.as_ref().unwrap();
        assert_eq!(
            state.live_count, 2,
            "the two lines, before anything is applied"
        );
        assert!(state.available_types.contains(&("Line".to_string(), 2)));
        assert!(!state.show, "highlighting starts off");
        assert!(app.tabs[i].scene.hover_highlight_handles().is_empty());

        let _ = app.update(Message::QSelect(QSelectMsg::SetShow(true)));
        let shown = app.tabs[i].scene.hover_highlight_handles();
        assert!(shown.contains(&first) && shown.contains(&second) && !shown.contains(&circle));
        assert_eq!(
            app.tabs[i].scene.session.selection_set.selected.len(),
            1,
            "showing doesn't select"
        );

        let _ = app.update(Message::QSelect(QSelectMsg::SetResult(QSelectResult::Add)));
        let _ = app.update(Message::QSelect(QSelectMsg::Apply));
        assert!(app.dialogs.qselect.is_none());
        assert_eq!(
            app.tabs[i].scene.session.selection_set.selected.len(),
            3,
            "the lines join the circle"
        );
        assert!(
            app.tabs[i].scene.hover_highlight_handles().is_empty(),
            "the highlight goes with the dialog"
        );

        let _ = app.update(Message::QSelect(QSelectMsg::Open));
        let state = app.dialogs.qselect.as_ref().unwrap();
        assert!(state.show, "Show is remembered");
        assert_eq!(state.result, QSelectResult::Add, "so is the result");
        let _ = app.update(Message::QSelect(QSelectMsg::SetResult(QSelectResult::Remove)));
        let _ = app.update(Message::QSelect(QSelectMsg::Apply));
        assert_eq!(app.tabs[i].scene.session.selection_set.selected.len(), 1);
        assert!(app.tabs[i].scene.session.selection_set.selected.contains(&circle));

        let _ = app.update(Message::QSelect(QSelectMsg::Open));
        let _ = app.update(Message::QSelect(QSelectMsg::Close));
        assert!(app.tabs[i].scene.hover_highlight_handles().is_empty());
    }
}

// ── quick_select ──
// How the application handles `QSelectMsg`, the messages of `crate::app::update::qselect`.

impl OpenCADStudio {
    pub(super) fn update_quick_select(&mut self, msg: QSelectMsg) -> Task<Message> {
        use crate::ui::window::quick_select::{edit, QSelectRefresh};
        let msg = match self.dialogs.qselect.as_mut() {
            Some(state) => match edit(state, msg) {
                Ok(refresh) => {
                    match refresh {
                        QSelectRefresh::Nothing => {}
                        QSelectRefresh::Matches => self.qselect_refresh_live(),
                        QSelectRefresh::ValuesAndMatches => {
                            self.qselect_refresh_values();
                            self.qselect_refresh_live();
                        }
                        QSelectRefresh::TypedValue => self.dialogs.qselect_input_pending = true,
                    }
                    return Task::none();
                }
                Err(msg) => msg,
            },
            None => msg,
        };
        match msg {
            QSelectMsg::Open => self.on_qselect_open(),
            QSelectMsg::Advanced => self.qselect_advanced(),
            QSelectMsg::Close => {
                self.qselect_clear_preview();
                if self.selection_ui.transparent_select.is_some() {
                    if let Some(state) = self.dialogs.qselect.take() {
                        self.dialogs.qselect_settings = Some((&state).into());
                    }
                    self.reset_modal_geometry();
                    return self.finish_transparent_select(None);
                }
                if let Some(state) = self.dialogs.qselect.take() {
                    self.dialogs.qselect_settings = Some((&state).into());
                }
                self.reset_modal_geometry();
                self.return_to_block_dialog(false);
                Task::none()
            }
            QSelectMsg::SetScope(scope) => {
                let i = self.active_tab;
                let available_types = self.tabs[i].scene.qselect_type_counts(scope);
                let type_filter = self.dialogs.qselect.as_ref().and_then(|state| {
                    state
                        .type_filter
                        .as_ref()
                        .filter(|selected| {
                            available_types.iter().any(|(item, _)| item == *selected)
                        })
                        .cloned()
                });
                let available_properties = self.tabs[i]
                    .scene
                    .qselect_properties(type_filter.as_deref(), scope);
                let candidate_count = self.tabs[i].scene.qselect_candidate_count(scope);
                if let Some(state) = self.dialogs.qselect.as_mut() {
                    state.scope = scope;
                    state.available_types = available_types;
                    state.available_properties = available_properties;
                    state.candidate_count = candidate_count;
                    state.type_filter = type_filter;
                    state.property = state.property.as_ref().and_then(|selected| {
                        state
                            .available_properties
                            .iter()
                            .find(|available| available.field == selected.field)
                            .cloned()
                    });
                    state.value.clear();
                    state.error = None;
                    state.normalize_operator();
                }
                self.qselect_refresh_values();
                self.qselect_refresh_live();
                Task::none()
            }
            QSelectMsg::SetType(t) => {
                let i = self.active_tab;
                let scope = self
                    .dialogs.qselect
                    .as_ref()
                    .map_or(crate::app::QSelectScope::CurrentSpace, |state| state.scope);
                let properties = self.tabs[i].scene.qselect_properties(t.as_deref(), scope);
                if let Some(state) = self.dialogs.qselect.as_mut() {
                    let kept_property = state.property.as_ref().and_then(|selected| {
                        properties
                            .iter()
                            .find(|available| available.field == selected.field)
                            .cloned()
                    });
                    state.type_filter = t;
                    state.available_properties = properties;
                    state.property = kept_property;
                    state.value.clear();
                    state.error = None;
                    state.normalize_operator();
                }
                self.qselect_refresh_values();
                self.qselect_refresh_live();
                Task::none()
            }
            QSelectMsg::SampleAdd => {
                self.on_qselect_sample_add();
                Task::none()
            }
            QSelectMsg::PickObject => self.on_qselect_pick_object(),
            QSelectMsg::Window => self.scope_window_pick(true),
            QSelectMsg::EditCondition(index) => {
                let condition = self
                    .dialogs.qselect
                    .as_ref()
                    .and_then(|state| state.conditions.get(index).cloned());
                if let Some(condition) = condition {
                    let scope = self.dialogs.qselect.as_ref().unwrap().scope;
                    let properties = self.tabs[self.active_tab]
                        .scene
                        .qselect_properties(condition.type_filter.as_deref(), scope);
                    if let Some(state) = self.dialogs.qselect.as_mut() {
                        state.available_properties = properties;
                        state.type_filter = condition.type_filter;
                        state.property = condition.property;
                        state.operator = condition.operator;
                        state.value = condition.value;
                        state.editing_condition = Some(index);
                        state.error = None;
                    }
                    self.qselect_refresh_values();
                }
                Task::none()
            }
            QSelectMsg::Apply => {
                let validation_error = self.dialogs.qselect.as_ref().and_then(|state| {
                    let candidate_count = self.tabs[self.active_tab]
                        .scene
                        .qselect_candidate_count(state.scope);
                    state.validation_error(candidate_count)
                });
                if let Some(error) = validation_error {
                    if let Some(state) = self.dialogs.qselect.as_mut() {
                        state.error = Some(error);
                    }
                    return Task::none();
                }
                let i = self.active_tab;
                let to_set = self.dialogs.qselect.as_ref().is_some_and(|state| {
                    state.target == crate::app::QSelectTarget::Set
                        && self.selection_ui.transparent_select.is_none()
                        && !self.block_dialog_waits()
                });
                if to_set {
                    let state = self.dialogs.qselect.as_ref().expect("checked above");
                    if let Some(problem) =
                        self.set_target_problem_in(i, state.target, state.result, &state.set_name)
                    {
                        let text = Self::set_target_problem_text(problem, &state.set_name);
                        if let Some(state) = self.dialogs.qselect.as_mut() {
                            state.error = Some(text);
                        }
                        return Task::none();
                    }
                }
                let Some(state) = self.dialogs.qselect.take() else {
                    return Task::none();
                };
                self.dialogs.qselect_settings = Some((&state).into());
                self.reset_modal_geometry();
                let conditions = if state.conditions.is_empty() {
                    vec![state.draft_condition()]
                } else {
                    state.conditions.clone()
                };
                let matches = self.qselect_cached_matches(state.scope, conditions, state.mode);
                self.qselect_clear_preview();
                if to_set {
                    return self.send_matches_to_set(state.result, &state.set_name, &matches);
                }
                let whole = self.selection_ui.transparent_select.is_some() || self.block_dialog_waits();
                let parts = if whole { QSelectParts::Objects } else { state.parts };
                let matched = self.select_found(i, std::sync::Arc::unwrap_or_clone(matches), state.result, parts);
                if self.selection_ui.transparent_select.is_some() {
                    return self.finish_transparent_select(Some(matched));
                }
                self.command_line
                    .push_output(crate::tf!("QSELECT: {} object(s) selected.", matched).as_ref());
                self.refresh_properties();
                if self.return_to_block_dialog(true) {
                    return Task::none();
                }
                // FILTER may be opened from a still-focused command input.
                // Release text focus so Delete and clipboard shortcuts act
                // on the resulting pick-first selection, not on that input.
                self.unfocus_widgets()
            }
            // `quick_select::edit` applied the rest, or no dialog is open.
            _ => Task::none(),
        }
    }
}
