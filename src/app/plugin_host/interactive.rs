// Plugin interactive-command adapters and preview conversion.

use super::*;
use crate::command::result::DocumentEdit;

fn plugin_input_kind_to_host(
    kind: ocs_plugin_api::host::InteractiveInputKind,
) -> crate::command::InputKind {
    match kind {
        // A point step that also takes text stays a point step, so snaps and the
        // coordinate boxes work; what is not a point reaches `on_text_input`.
        ocs_plugin_api::host::InteractiveInputKind::Point
        | ocs_plugin_api::host::InteractiveInputKind::PointOrText { .. } => {
            crate::command::InputKind::Point
        }
        ocs_plugin_api::host::InteractiveInputKind::SingleToken => {
            crate::command::InputKind::SingleToken
        }
        ocs_plugin_api::host::InteractiveInputKind::FreeText => crate::command::InputKind::FreeText,
        ocs_plugin_api::host::InteractiveInputKind::Number(_) => {
            crate::command::InputKind::SingleToken
        }
    }
}

/// Whether a plugin's point step of `kind` also takes typed keywords.
fn plugin_point_takes_text(kind: ocs_plugin_api::host::InteractiveInputKind) -> bool {
    use ocs_plugin_api::host::InteractiveInputKind;
    matches!(kind, InteractiveInputKind::PointOrText { .. })
}

/// Whether a bare number answers a plugin's point step of `kind`.
fn plugin_step_reads_number(kind: ocs_plugin_api::host::InteractiveInputKind) -> bool {
    use ocs_plugin_api::host::InteractiveInputKind;
    matches!(kind, InteractiveInputKind::PointOrText { number: Some(_) })
}

/// Whether a plugin's step of `kind` is handed `text`, once the host found no
/// point in it. A point step that takes text leaves a bare number to direct
/// distance entry unless the number is its own answer.
fn plugin_step_takes_text(kind: ocs_plugin_api::host::InteractiveInputKind, text: &str) -> bool {
    use ocs_plugin_api::host::InteractiveInputKind;
    match kind {
        InteractiveInputKind::PointOrText { number: Some(_) } => true,
        InteractiveInputKind::PointOrText { number: None } => {
            !text.contains(|c: char| c.is_ascii_digit())
                || crate::entities::common::parse_length(text).is_none()
        }
        _ => plugin_input_kind_to_host(kind).wants_text(),
    }
}

/// The text a plugin's step receives: at a step that reads a number, the typed
/// text read with the entry reader for its kind, as the plain number. Text that does
/// not read as one (a keyword the plugin offers) is handed on as typed, so
/// the plugin's own check answers it.
fn plugin_step_text(kind: ocs_plugin_api::host::InteractiveInputKind, text: &str) -> String {
    use crate::entities::entry::{parse_entry, EntryKind};
    use ocs_plugin_api::host::{InteractiveInputKind, NumberKind};
    let entry_kind = match kind {
        InteractiveInputKind::Number(NumberKind::Real)
        | InteractiveInputKind::PointOrText { number: Some(NumberKind::Real) } => EntryKind::Scalar,
        InteractiveInputKind::Number(NumberKind::Integer)
        | InteractiveInputKind::PointOrText { number: Some(NumberKind::Integer) } => EntryKind::Count,
        _ => return text.to_string(),
    };
    parse_entry(text, entry_kind).map_or_else(|_| text.to_string(), |n| n.to_string())
}

/// Bridges a plugin's [`InteractiveCommand`](ocs_plugin_api::host::InteractiveCommand)
/// to the host's internal `CadCommand`, so a plugin tool drives the host's
/// point-collection flow (viewport clicks or `--serve` coordinates) just like a
/// built-in tool.
pub(super) struct PluginInteractiveAdapter {
    pub(super) inner: Box<dyn ocs_plugin_api::host::InteractiveCommand>,
    cached_preview_entities: Vec<document::EntityType>,
    cached_preview_hidden: Vec<Handle>,
}

impl PluginInteractiveAdapter {
    pub(super) fn new(inner: Box<dyn ocs_plugin_api::host::InteractiveCommand>) -> Self {
        Self {
            inner,
            cached_preview_entities: Vec::new(),
            cached_preview_hidden: Vec::new(),
        }
    }
}

impl crate::command::CadCommand for PluginInteractiveAdapter {
    fn name(&self) -> &'static str {
        "PLUGIN"
    }
    // Every call into the plugin runs under a panic guard (#145): a buggy plugin
    // that panics mid-command leaves the host running — the command just ends.
    fn prompt(&self) -> String {
        crate::plugin::guard("InteractiveCommand::prompt", || self.inner.prompt())
            .unwrap_or_default()
    }
    fn on_point(&mut self, pt: glam::DVec3) -> crate::command::CmdResult {
        crate::plugin::guard("InteractiveCommand::on_point", || {
            self.inner.on_point([pt.x, pt.y, pt.z])
        })
        .map(plugin_step_to_result)
        .unwrap_or(crate::command::CmdResult::Cancel)
    }
    fn on_enter(&mut self) -> crate::command::CmdResult {
        crate::plugin::guard("InteractiveCommand::on_enter", || self.inner.on_enter())
            .map(plugin_step_to_result)
            .unwrap_or(crate::command::CmdResult::Cancel)
    }
    fn on_undo_step(&mut self) -> Option<crate::command::CmdResult> {
        crate::plugin::guard("InteractiveCommand::on_undo_step", || {
            self.inner.on_undo_step()
        })
        .flatten()
        .map(plugin_step_to_result)
    }
    fn needs_entity_pick(&self) -> bool {
        crate::plugin::guard("InteractiveCommand::needs_object_pick", || {
            self.inner.needs_object_pick()
        })
        .unwrap_or(false)
    }
    fn on_entity_pick(&mut self, handle: Handle, pt: glam::DVec3) -> crate::command::CmdResult {
        crate::plugin::guard("InteractiveCommand::on_object_pick", || {
            self.inner.on_object_pick(handle, [pt.x, pt.y, pt.z])
        })
        .map(plugin_step_to_result)
        .unwrap_or(crate::command::CmdResult::Cancel)
    }
    fn on_preview_wires(
        &mut self,
        pt: glam::DVec3,
    ) -> Vec<crate::scene::model::wire_model::WireModel> {
        let raw_wires = crate::plugin::guard("InteractiveCommand::on_cursor_move", || {
            self.inner.on_cursor_move([pt.x, pt.y, pt.z])
        })
        .unwrap_or_default();
        let (wires, entities, hidden) = split_preview_wires(raw_wires);
        self.cached_preview_entities = entities;
        self.cached_preview_hidden = hidden;
        wires
    }
    fn input_kind(&self) -> crate::command::InputKind {
        crate::plugin::guard("InteractiveCommand::input_kind", || self.inner.input_kind())
            .map(plugin_input_kind_to_host)
            .unwrap_or_default()
    }
    fn point_step_accepts_keywords(&self) -> bool {
        crate::plugin::guard("InteractiveCommand::input_kind", || self.inner.input_kind())
            .is_some_and(plugin_point_takes_text)
    }
    fn point_step_reads_number(&self) -> bool {
        crate::plugin::guard("InteractiveCommand::input_kind", || self.inner.input_kind())
            .is_some_and(plugin_step_reads_number)
    }
    fn on_text_input(&mut self, text: &str) -> Option<crate::command::CmdResult> {
        let kind =
            crate::plugin::guard("InteractiveCommand::input_kind", || self.inner.input_kind())
                .unwrap_or_default();
        if !plugin_step_takes_text(kind, text) {
            return None;
        }
        let text = plugin_step_text(kind, text);
        Some(
            crate::plugin::guard("InteractiveCommand::on_text_input", || {
                self.inner.on_text_input(&text)
            })
            .map(plugin_step_to_result)
            .unwrap_or(crate::command::CmdResult::Cancel),
        )
    }

    fn plugin_command(&self) -> Option<&dyn crate::command::PluginCommand> {
        Some(self)
    }

    fn plugin_command_mut(&mut self) -> Option<&mut dyn crate::command::PluginCommand> {
        Some(self)
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn drag_selection(&self) -> Option<&dyn crate::command::DragSelection> {
        Some(self)
    }

    fn drag_selection_mut(&mut self) -> Option<&mut dyn crate::command::DragSelection> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
        Some(self)
    }

    fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
        Some(self)
    }

    fn commit_preferences(&self) -> Option<&dyn crate::command::CommitPreferences> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn preview_extras_mut(&mut self) -> Option<&mut dyn crate::command::PreviewExtras> {
        Some(self)
    }
}

impl crate::command::PreviewExtras for PluginInteractiveAdapter {
    fn preview_entities(
        &mut self,
        _document: &document::Document,
        _pt: glam::DVec3,
    ) -> Vec<document::EntityType> {
        self.cached_preview_entities.clone()
    }

    fn preview_hidden_handles(&self) -> &[Handle] {
        &self.cached_preview_hidden
    }
}

impl crate::command::SelectionGathering for PluginInteractiveAdapter {
    fn is_selection_gathering(&self) -> bool {
        crate::plugin::guard("InteractiveCommand::is_selection_gathering", || {
            self.inner.is_selection_gathering()
        })
        .unwrap_or(false)
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> crate::command::CmdResult {
        crate::plugin::guard("InteractiveCommand::on_selection_complete", || {
            self.inner.on_selection_complete(handles)
        })
        .map(plugin_step_to_result)
        .unwrap_or(crate::command::CmdResult::Cancel)
    }
}

impl crate::command::CommitPreferences for PluginInteractiveAdapter {
    fn preserve_commit_style(&self) -> bool {
        true
    }
    fn preserve_commit_layer(&self) -> bool {
        true
    }
}

impl crate::command::DialogCommand for PluginInteractiveAdapter {
    fn modal_dialog(&self) -> Option<ocs_plugin_api::dialog::DialogDef> {
        crate::plugin::guard("InteractiveCommand::modal_dialog", || {
            self.inner.modal_dialog()
        })
        .unwrap_or(None)
    }
    fn on_dialog_response(
        &mut self,
        response: ocs_plugin_api::dialog::DialogResponse,
    ) -> crate::command::CmdResult {
        crate::plugin::guard("InteractiveCommand::on_dialog_response", || {
            self.inner.on_dialog_response(response)
        })
        .map(plugin_step_to_result)
        .unwrap_or(crate::command::CmdResult::Cancel)
    }
    fn on_dialog_action(
        &mut self,
        event: ocs_plugin_api::dialog::DialogEvent,
    ) -> ocs_plugin_api::dialog::DialogActionResponse {
        crate::plugin::guard("InteractiveCommand::on_dialog_action", || {
            self.inner.on_dialog_action(event)
        })
        .unwrap_or(ocs_plugin_api::dialog::DialogActionResponse::None)
    }
}

impl crate::command::EntityPickOptions for PluginInteractiveAdapter {
    fn entity_pick_highlights_hover(&self) -> bool {
        crate::command::CadCommand::needs_entity_pick(self)
            || crate::command::SelectionGathering::is_selection_gathering(self)
    }
}

impl crate::command::DragSelection for PluginInteractiveAdapter {
    fn accepts_drag_selection(&self) -> bool {
        crate::plugin::guard("InteractiveCommand::accepts_drag_selection", || {
            self.inner.accepts_drag_selection()
        })
        .unwrap_or(false)
    }
}

impl crate::command::SelectionOptions for PluginInteractiveAdapter {
    fn selection_rejects_locked_layers(&self) -> bool {
        crate::plugin::guard(
            "InteractiveCommand::selection_rejects_locked_layers",
            || self.inner.selection_rejects_locked_layers(),
        )
        .unwrap_or(false)
    }
}

impl crate::command::PluginCommand for PluginInteractiveAdapter {
    fn is_plugin_command(&self) -> bool {
        true
    }
    fn take_pending_panel_updates(
        &mut self,
    ) -> Vec<(
        String,
        std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>,
    )> {
        crate::plugin::guard("InteractiveCommand::take_pending_panel_updates", || {
            self.inner.take_pending_panel_updates()
        })
        .unwrap_or_default()
    }
    fn drafting_base(&self) -> Option<glam::DVec3> {
        crate::plugin::guard("InteractiveCommand::drafting_base", || self.inner.drafting_base())
            .flatten()
            .map(glam::DVec3::from_array)
    }
}

/// Bridges an out-of-process plugin's interactive command to the host's
/// `CadCommand`. Events are sent over IPC and the returned `CommandStep` is
/// translated into a `CmdResult`. Prompt and object-pick mode are cached and
/// refreshed after each event.
pub(crate) struct PluginProcessInteractiveAdapter {
    pub process: std::sync::Arc<ocs_plugin_api::process::PluginProcess>,
    pub command_id: u64,
    prompt: Option<String>,
    input_kind: ocs_plugin_api::host::InteractiveInputKind,
    needs_entity_pick: Option<bool>,
    is_selection_gathering: Option<bool>,
    accepts_drag_selection: Option<bool>,
    selection_rejects_locked_layers: Option<bool>,
    drafting_base: Option<[f64; 3]>,
    is_done: bool,
    /// The event of the step the host runs next (`CmdResult::PluginStep`).
    pending: Option<ocs_plugin_api::ipc::protocol::InteractiveEvent>,
    /// Native entity previews returned by the latest `on_cursor_move` call (API v116).
    cached_preview_entities: Vec<document::EntityType>,
    /// Source entity handles hidden while `cached_preview_entities` are shown.
    cached_preview_hidden: Vec<Handle>,
}

impl PluginProcessInteractiveAdapter {
    pub(crate) fn new(
        process: std::sync::Arc<ocs_plugin_api::process::PluginProcess>,
        command_id: u64,
    ) -> Self {
        let prompt = process.get_prompt(command_id).ok();
        let input_kind = process.get_input_kind(command_id).unwrap_or_default();
        let needs_entity_pick = process.needs_entity_pick(command_id).ok();
        let is_selection_gathering = process.is_selection_gathering(command_id).ok();
        let accepts_drag_selection = process.accepts_drag_selection(command_id).ok();
        let selection_rejects_locked_layers =
            process.selection_rejects_locked_layers(command_id).ok();
        let drafting_base = process.get_drafting_base(command_id).ok().flatten();
        Self {
            process,
            command_id,
            prompt,
            input_kind,
            needs_entity_pick,
            is_selection_gathering,
            accepts_drag_selection,
            selection_rejects_locked_layers,
            drafting_base,
            is_done: false,
            pending: None,
            cached_preview_entities: Vec::new(),
            cached_preview_hidden: Vec::new(),
        }
    }

    /// Keep `event` for the host to run as a step with the drawing behind
    /// it: a plugin command may read system variables and change symbol
    /// tables while it handles the event.
    fn defer(
        &mut self,
        event: ocs_plugin_api::ipc::protocol::InteractiveEvent,
    ) -> crate::command::CmdResult {
        self.pending = Some(event);
        crate::command::CmdResult::PluginStep
    }

    /// Note whether `result` ended the command, else read its next prompt.
    fn after_step(&mut self, result: &crate::command::CmdResult) {
        if matches!(
            result,
            crate::command::CmdResult::Edit(DocumentEdit::CommitAndExit(_))
                | crate::command::CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(_))
                | crate::command::CmdResult::Edit(DocumentEdit::CommitEntitiesAndReport(..))
                | crate::command::CmdResult::Done
                | crate::command::CmdResult::Script(_)
                | crate::command::CmdResult::Cancel
        ) {
            self.is_done = true;
            self.cached_preview_entities.clear();
            self.cached_preview_hidden.clear();
        } else {
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        self.prompt = self.process.get_prompt(self.command_id).ok();
        self.input_kind = self
            .process
            .get_input_kind(self.command_id)
            .unwrap_or_default();
        self.needs_entity_pick = self.process.needs_entity_pick(self.command_id).ok();
        self.is_selection_gathering = self.process.is_selection_gathering(self.command_id).ok();
        self.accepts_drag_selection = self.process.accepts_drag_selection(self.command_id).ok();
        self.selection_rejects_locked_layers = self
            .process
            .selection_rejects_locked_layers(self.command_id)
            .ok();
        self.drafting_base = self.process.get_drafting_base(self.command_id).ok().flatten();
    }

    fn cancel(&mut self) {
        self.cached_preview_entities.clear();
        self.cached_preview_hidden.clear();
        if !self.is_done {
            self.is_done = true;
            use ocs_plugin_api::ipc::protocol::InteractiveEvent;
            let _ = self
                .process
                .interactive_event(self.command_id, InteractiveEvent::Cancel);
        }
    }
}

impl Drop for PluginProcessInteractiveAdapter {
    fn drop(&mut self) {
        // Tell the command it was cancelled before the runner forgets it:
        // a plugin waiting on a step would otherwise never be released.
        self.cancel();
        let _ = self.process.drop_interactive(self.command_id);
    }
}

impl crate::command::CadCommand for PluginProcessInteractiveAdapter {
    fn name(&self) -> &'static str {
        "PLUGIN"
    }
    fn prompt(&self) -> String {
        self.prompt.clone().unwrap_or_default()
    }
    fn on_point(&mut self, pt: glam::DVec3) -> crate::command::CmdResult {
        use ocs_plugin_api::ipc::protocol::InteractiveEvent;
        let ev = InteractiveEvent::Point([pt.x, pt.y, pt.z]);
        self.defer(ev)
    }
    fn on_enter(&mut self) -> crate::command::CmdResult {
        use ocs_plugin_api::ipc::protocol::InteractiveEvent;
        let ev = InteractiveEvent::Enter;
        self.defer(ev)
    }
    fn on_undo_step(&mut self) -> Option<crate::command::CmdResult> {
        if self.is_done {
            return None;
        }
        // `None` (the command declines, the plugin predates API v24, or the
        // call failed) leaves Ctrl+Z to the document undo.
        let step = self.process.undo_step(self.command_id).ok().flatten()?;
        let result = plugin_step_to_result(step);
        if matches!(
            result,
            crate::command::CmdResult::Edit(DocumentEdit::CommitAndExit(_))
                | crate::command::CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(_))
                | crate::command::CmdResult::Edit(DocumentEdit::CommitEntitiesAndReport(..))
                | crate::command::CmdResult::Done
                | crate::command::CmdResult::Script(_)
                | crate::command::CmdResult::Cancel
        ) {
            self.is_done = true;
            self.cached_preview_entities.clear();
            self.cached_preview_hidden.clear();
        } else {
            self.refresh();
        }
        Some(result)
    }
    fn on_escape(&mut self) -> crate::command::CmdResult {
        self.cancel();
        crate::command::CmdResult::Cancel
    }
    fn needs_entity_pick(&self) -> bool {
        self.needs_entity_pick.unwrap_or(false)
    }
    fn on_entity_pick(&mut self, handle: Handle, pt: glam::DVec3) -> crate::command::CmdResult {
        use ocs_plugin_api::ipc::protocol::InteractiveEvent;
        let ev = InteractiveEvent::ObjectPick {
            handle,
            pt: [pt.x, pt.y, pt.z],
        };
        self.defer(ev)
    }
    fn on_preview_wires(
        &mut self,
        pt: glam::DVec3,
    ) -> Vec<crate::scene::model::wire_model::WireModel> {
        let raw_wires = self
            .process
            .on_cursor_move(self.command_id, [pt.x, pt.y, pt.z])
            .unwrap_or_default();
        let (wires, entities, hidden) = split_preview_wires(raw_wires);
        self.cached_preview_entities = entities;
        self.cached_preview_hidden = hidden;
        wires
    }
    fn input_kind(&self) -> crate::command::InputKind {
        plugin_input_kind_to_host(self.input_kind)
    }
    fn point_step_accepts_keywords(&self) -> bool {
        plugin_point_takes_text(self.input_kind)
    }
    fn point_step_reads_number(&self) -> bool {
        plugin_step_reads_number(self.input_kind)
    }
    fn on_text_input(&mut self, text: &str) -> Option<crate::command::CmdResult> {
        if !plugin_step_takes_text(self.input_kind, text) {
            return None;
        }
        use ocs_plugin_api::ipc::protocol::InteractiveEvent;
        let ev = InteractiveEvent::TextInput(plugin_step_text(self.input_kind, text));
        Some(self.defer(ev))
    }

    fn plugin_command(&self) -> Option<&dyn crate::command::PluginCommand> {
        Some(self)
    }

    fn plugin_command_mut(&mut self) -> Option<&mut dyn crate::command::PluginCommand> {
        Some(self)
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn drag_selection(&self) -> Option<&dyn crate::command::DragSelection> {
        Some(self)
    }

    fn drag_selection_mut(&mut self) -> Option<&mut dyn crate::command::DragSelection> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn dialog_command(&self) -> Option<&dyn crate::command::DialogCommand> {
        Some(self)
    }

    fn dialog_command_mut(&mut self) -> Option<&mut dyn crate::command::DialogCommand> {
        Some(self)
    }

    fn commit_preferences(&self) -> Option<&dyn crate::command::CommitPreferences> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn preview_extras_mut(&mut self) -> Option<&mut dyn crate::command::PreviewExtras> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for PluginProcessInteractiveAdapter {
    fn is_selection_gathering(&self) -> bool {
        self.is_selection_gathering.unwrap_or(false)
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> crate::command::CmdResult {
        use ocs_plugin_api::ipc::protocol::InteractiveEvent;
        let ev = InteractiveEvent::SelectionComplete(handles);
        self.defer(ev)
    }
}

impl crate::command::CommitPreferences for PluginProcessInteractiveAdapter {
    fn preserve_commit_style(&self) -> bool {
        true
    }
    fn preserve_commit_layer(&self) -> bool {
        true
    }
}

impl crate::command::DialogCommand for PluginProcessInteractiveAdapter {
    fn modal_dialog(&self) -> Option<ocs_plugin_api::dialog::DialogDef> {
        self.process
            .get_modal_dialog(self.command_id)
            .ok()
            .flatten()
    }
    fn on_dialog_action(
        &mut self,
        event: ocs_plugin_api::dialog::DialogEvent,
    ) -> ocs_plugin_api::dialog::DialogActionResponse {
        // A runner without `DialogAction` answers with an error; the host
        // then falls back to the panel-action notification.
        self.process
            .dialog_action(self.command_id, event)
            .unwrap_or(ocs_plugin_api::dialog::DialogActionResponse::None)
    }
    fn on_dialog_response(
        &mut self,
        response: ocs_plugin_api::dialog::DialogResponse,
    ) -> crate::command::CmdResult {
        use ocs_plugin_api::ipc::protocol::InteractiveEvent;
        let ev = InteractiveEvent::DialogResponse(response);
        self.defer(ev)
    }
}

impl crate::command::EntityPickOptions for PluginProcessInteractiveAdapter {
    fn entity_pick_highlights_hover(&self) -> bool {
        self.needs_entity_pick.unwrap_or(false) || self.is_selection_gathering.unwrap_or(false)
    }
}

impl crate::command::DragSelection for PluginProcessInteractiveAdapter {
    fn accepts_drag_selection(&self) -> bool {
        self.accepts_drag_selection.unwrap_or(false)
    }
}

impl crate::command::SelectionOptions for PluginProcessInteractiveAdapter {
    fn selection_rejects_locked_layers(&self) -> bool {
        self.selection_rejects_locked_layers.unwrap_or(false)
    }
}

impl crate::command::PluginCommand for PluginProcessInteractiveAdapter {
    fn is_plugin_command(&self) -> bool {
        true
    }
    fn owner_plugin_id(&self) -> Option<&str> {
        Some(self.process.id())
    }
    fn plugin_command_id(&self) -> Option<u64> {
        Some(self.command_id)
    }
    fn drafting_base(&self) -> Option<glam::DVec3> {
        self.drafting_base.map(glam::DVec3::from_array)
    }
    fn run_step(&mut self, host: &mut dyn ocs_plugin_api::host::HostApi) -> crate::command::CmdResult {
        let Some(event) = self.pending.take() else {
            return crate::command::CmdResult::NeedPoint;
        };
        // API v52 (stage S09): a pick on an object of a registered kind is
        // answered as a reference, with the picked element's slot where the
        // host can name one; every other pick keeps the legacy event. The
        // upgrade reads the drawing behind the step only.
        let event = crate::plugin::picks::upgrade_pick_event(
            host.document(),
            self.process.manifest().api_version,
            event,
        );
        let result = self
            .process
            .interactive_event_hosted(host, self.command_id, event)
            .map(plugin_step_to_result)
            .unwrap_or(crate::command::CmdResult::Cancel);
        self.after_step(&result);
        result
    }
    fn dialog_action_hosted(
        &mut self,
        host: &mut dyn ocs_plugin_api::host::HostApi,
        event: ocs_plugin_api::dialog::DialogEvent,
    ) -> Option<ocs_plugin_api::dialog::DialogActionResponse> {
        // A runner without `DialogAction` answers with an error; the host
        // then falls back to the panel-action notification.
        Some(
            self.process
                .dialog_action_hosted(host, self.command_id, event)
                .unwrap_or(ocs_plugin_api::dialog::DialogActionResponse::None),
        )
    }
}

/// Convert plugin-declared preview wires into scene wire models, plus any
/// native entity previews (`PreviewWire::Entity`, API v116, capped at
/// `MAX_PLUGIN_PREVIEW_ENTITIES`) and non-null source handles to hide while
/// those previews are active.
pub(in crate::app) fn split_preview_wires(
    raw_wires: Vec<ocs_plugin_api::host::PreviewWire>,
) -> (
    Vec<crate::scene::model::wire_model::WireModel>,
    Vec<document::EntityType>,
    Vec<Handle>,
) {
    use crate::scene::model::wire_model::{TangentGeom, WireModel};
    use ocs_plugin_api::host::{PreviewWire, MAX_PLUGIN_PREVIEW_ENTITIES};

    let mut wires = Vec::new();
    let mut entities = Vec::new();
    let mut hidden = Vec::new();

    for w in raw_wires {
        match w {
            PreviewWire::Polyline { points, color } => {
                if points.len() < 2 {
                    continue;
                }
                let c = color.unwrap_or(WireModel::CYAN);
                wires.push(WireModel::solid_f64("rubber_band".into(), points, c, false));
            }
            PreviewWire::Circle {
                center,
                radius,
                color,
            } => {
                if radius <= 0.0 || !radius.is_finite() {
                    continue;
                }
                let c = color.unwrap_or(WireModel::CYAN);
                // Two opposite diameter points ensure OCS's viewport frame-cache
                // (render_signature) detects cursor motion and triggers 60-120 FPS
                // redraws without requiring polar snap or artificial guide lines.
                let points = vec![
                    [center[0] - radius, center[1], center[2]],
                    [center[0] + radius, center[1], center[2]],
                ];
                let mut wire = WireModel::solid_f64("rubber_band".into(), points, c, false);
                wire.tangent_geoms.push(TangentGeom::PlanarCircle {
                    center,
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius,
                });
                wires.push(wire);
            }
            PreviewWire::Arc {
                center,
                radius,
                start_angle_rad,
                end_angle_rad,
                color,
            } => {
                if radius <= 0.0 || !radius.is_finite() {
                    continue;
                }
                let c = color.unwrap_or(WireModel::CYAN);
                // Start and end points along the circumference ensure OCS's viewport
                // frame-cache (render_signature) detects cursor motion and triggers
                // 60-120 FPS redraws without requiring polar snap or artificial guide lines.
                let p_start = [
                    center[0] + radius * start_angle_rad.cos(),
                    center[1] + radius * start_angle_rad.sin(),
                    center[2],
                ];
                let p_end = [
                    center[0] + radius * end_angle_rad.cos(),
                    center[1] + radius * end_angle_rad.sin(),
                    center[2],
                ];
                let points = vec![p_start, p_end];
                let mut wire = WireModel::solid_f64("rubber_band".into(), points, c, false);
                wire.tangent_geoms.push(TangentGeom::Arc {
                    center,
                    axis_x: [1.0, 0.0, 0.0],
                    axis_y: [0.0, 1.0, 0.0],
                    radius,
                    start_angle: start_angle_rad,
                    end_angle: end_angle_rad,
                });
                wires.push(wire);
            }
            PreviewWire::Entity(entity) => {
                if entities.len() >= MAX_PLUGIN_PREVIEW_ENTITIES {
                    continue;
                }
                let h = entity.common().handle;
                if !h.is_null() && !hidden.contains(&h) {
                    hidden.push(h);
                }
                entities.push(*entity);
            }
        }
    }

    (wires, entities, hidden)
}

/// Convert plugin-declared preview wires to scene wire models. Shared by the
/// interactive-command previews and the custom-grip drag previews (API v11).
pub(in crate::app) fn convert_preview_wires(
    raw_wires: Vec<ocs_plugin_api::host::PreviewWire>,
) -> Vec<crate::scene::model::wire_model::WireModel> {
    split_preview_wires(raw_wires).0
}

impl crate::command::PreviewExtras for PluginProcessInteractiveAdapter {
    fn preview_entities(
        &mut self,
        _document: &document::Document,
        _pt: glam::DVec3,
    ) -> Vec<document::EntityType> {
        self.cached_preview_entities.clone()
    }

    fn preview_hidden_handles(&self) -> &[Handle] {
        &self.cached_preview_hidden
    }
}

fn plugin_step_to_result(step: ocs_plugin_api::host::CommandStep) -> crate::command::CmdResult {
    use crate::command::CmdResult;
    use ocs_plugin_api::host::CommandStep;
    match step {
        CommandStep::NeedPoint => CmdResult::NeedPoint,
        CommandStep::Commit(e) => CmdResult::Edit(DocumentEdit::CommitEntity(e)),
        CommandStep::CommitMany(es) => CmdResult::Edit(DocumentEdit::CommitEntities(es)),
        CommandStep::CommitAndEnd(e) => CmdResult::Edit(DocumentEdit::CommitAndExit(e)),
        CommandStep::CommitManyAndEnd(es) => CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(es)),
        CommandStep::Done => CmdResult::Done,
        CommandStep::Dispatch(script) => CmdResult::Script(script),
        CommandStep::Cancel => CmdResult::Cancel,
    }
}

/// Holds a plugin command's place in its tab while the host runs one of its
/// steps (`CmdResult::PluginStep`) with the command taken out: the command run
/// stays open and the step's table changes join the command's undo group.
pub(crate) struct PluginStepStandIn {
    prompt: String,
    owner_plugin_id: Option<String>,
    command_id: Option<u64>,
}

impl PluginStepStandIn {
    pub(crate) fn of(command: &dyn crate::command::CadCommand) -> Self {
        let plugin = command.plugin_command();
        Self {
            prompt: command.prompt(),
            owner_plugin_id: plugin.and_then(|p| p.owner_plugin_id()).map(str::to_string),
            command_id: plugin.and_then(|p| p.plugin_command_id()),
        }
    }
}

impl crate::command::CadCommand for PluginStepStandIn {
    fn name(&self) -> &'static str {
        "PLUGIN"
    }
    fn prompt(&self) -> String {
        self.prompt.clone()
    }
    fn on_point(&mut self, _pt: glam::DVec3) -> crate::command::CmdResult {
        crate::command::CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> crate::command::CmdResult {
        crate::command::CmdResult::NeedPoint
    }
    fn plugin_command(&self) -> Option<&dyn crate::command::PluginCommand> {
        Some(self)
    }
    fn plugin_command_mut(&mut self) -> Option<&mut dyn crate::command::PluginCommand> {
        Some(self)
    }
}

impl crate::command::PluginCommand for PluginStepStandIn {
    fn is_plugin_command(&self) -> bool {
        true
    }
    fn owner_plugin_id(&self) -> Option<&str> {
        self.owner_plugin_id.as_deref()
    }
    fn plugin_command_id(&self) -> Option<u64> {
        self.command_id
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::command::CadCommand;
    use ocs_plugin_api::host::{CommandStep, InteractiveCommand, InteractiveInputKind, NumberKind};
    use std::sync::{Arc, Mutex};

    /// A plugin step of `kind` that keeps the text it is handed.
    struct Step {
        kind: InteractiveInputKind,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl InteractiveCommand for Step {
        fn prompt(&self) -> String {
            "Enter number:".into()
        }
        fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
            CommandStep::NeedPoint
        }
        fn input_kind(&self) -> InteractiveInputKind {
            self.kind
        }
        fn on_text_input(&mut self, text: &str) -> CommandStep {
            self.seen.lock().unwrap().push(text.to_string());
            CommandStep::NeedPoint
        }
        fn on_enter(&mut self) -> CommandStep {
            CommandStep::Done
        }
    }

    fn handed_on(kind: InteractiveInputKind, typed: &str) -> String {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut adapter = PluginInteractiveAdapter::new(Box::new(Step {
            kind,
            seen: Arc::clone(&seen),
        }));
        let _ = adapter.on_text_input(typed);
        let text = seen.lock().unwrap().pop();
        text.expect("the plugin is handed the text")
    }

    #[test]
    fn a_number_step_hands_the_plugin_the_number_it_reads() {
        let real = InteractiveInputKind::Number(NumberKind::Real);
        let integer = InteractiveInputKind::Number(NumberKind::Integer);
        assert_eq!(handed_on(real, "=3/2"), "1.5");
        assert_eq!(handed_on(integer, "=2*3"), "6");
        // A fraction or a keyword reaches the plugin as typed, for its own
        // check.
        assert_eq!(handed_on(integer, "2.5"), "2.5");
        assert_eq!(handed_on(integer, "=5/2"), "=5/2");
        assert_eq!(handed_on(real, "Exit"), "Exit");
        // Other text steps are handed the text unchanged.
        assert_eq!(handed_on(InteractiveInputKind::SingleToken, "=2*3"), "=2*3");
    }

    /// What the plugin was handed, `None` when the host kept the text.
    fn offered(kind: InteractiveInputKind, typed: &str) -> Option<String> {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut adapter = PluginInteractiveAdapter::new(Box::new(Step {
            kind,
            seen: Arc::clone(&seen),
        }));
        assert_eq!(adapter.input_kind(), crate::command::InputKind::Point, "{typed}");
        let taken = adapter.on_text_input(typed).is_some();
        let text = seen.lock().unwrap().pop();
        assert_eq!(taken, text.is_some(), "{typed}");
        text
    }

    #[test]
    fn a_point_step_that_takes_text_is_handed_what_is_not_a_point() {
        let point = InteractiveInputKind::PointOrText { number: None };
        let number = InteractiveInputKind::PointOrText { number: Some(NumberKind::Real) };
        // A keyword reaches both; a plain point step still gets no text.
        assert_eq!(offered(point, "Exit").as_deref(), Some("Exit"));
        assert_eq!(offered(number, "Exit").as_deref(), Some("Exit"));
        assert_eq!(offered(InteractiveInputKind::Point, "Exit"), None);
        // A number is a distance along the cursor for the first, the answer
        // of the second.
        assert_eq!(offered(point, "25"), None);
        assert_eq!(offered(number, "25").as_deref(), Some("25"));
        assert_eq!(offered(number, "=3/2").as_deref(), Some("1.5"));
        assert_eq!(offered(number, "45d30'").as_deref(), Some("45d30'"));
    }

    #[test]
    fn preview_wire_entity_extracts_text_hidden_handles_cap_and_tessellates_glyphs() {
        use ocs_plugin_api::host::{PreviewWire, MAX_PLUGIN_PREVIEW_ENTITIES};

        let mut txt = document::entities::Text::new();
        txt.value = "ALIGN".into();
        txt.height = 2.5;
        txt.insertion_point = document::types::Vector3::new(10.0, 20.0, 0.0);
        txt.common.handle = Handle::new(0x123);

        let mut mt = document::entities::MText {
            value: "MULTI".into(),
            height: 3.0,
            insertion_point: document::types::Vector3::new(5.0, 6.0, 0.0),
            ..Default::default()
        };
        mt.common.handle = Handle::NULL;

        let raw = vec![
            PreviewWire::line([0.0; 3], [1.0, 0.0, 0.0], None),
            PreviewWire::entity(document::EntityType::Text(Box::new(txt.clone()))),
            PreviewWire::entity(document::EntityType::MText(Box::new(mt))),
        ];
        // Verify IPC serde roundtrip on PreviewWire::Entity
        let json = serde_json::to_string(&raw).expect("serialize PreviewWire::Entity");
        let roundtripped: Vec<PreviewWire> =
            serde_json::from_str(&json).expect("deserialize PreviewWire::Entity");
        let (wires, entities, hidden) = split_preview_wires(roundtripped);
        assert_eq!(wires.len(), 1);
        assert_eq!(entities.len(), 2);
        assert_eq!(
            hidden,
            vec![Handle::new(0x123)],
            "only non-null handles should be hidden"
        );

        // Verify Scene::wires_for_entities produces real GPU SDF text vertices
        let mut app = crate::app::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let tessellated = app.tabs[app.active_tab].scene.wires_for_entities(&entities);
        let text_vert_count: usize = tessellated.iter().map(|w| w.text_verts.len()).sum();
        assert!(
            text_vert_count > 0,
            "Scene::wires_for_entities must produce GPU text_verts for PreviewWire::Entity Text/MText"
        );

        // Verify MAX_PLUGIN_PREVIEW_ENTITIES cap is enforced
        let flooded: Vec<PreviewWire> = (0..(MAX_PLUGIN_PREVIEW_ENTITIES + 10))
            .map(|_| PreviewWire::entity(document::EntityType::Text(Box::new(txt.clone()))))
            .collect();
        let (_, capped, _) = split_preview_wires(flooded);
        assert_eq!(capped.len(), MAX_PLUGIN_PREVIEW_ENTITIES);
    }
}

#[cfg(test)]
#[path = "point_text_tests.rs"]
mod point_text_tests;
