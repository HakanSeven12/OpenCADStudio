//! Command-result driver: routes [`CmdResult`]s from interactive commands into host state.
//!
//! # Router (no wildcard)
//!
//! `apply_cmd_result_inner` is a thin exhaustive `match` over [`CmdResult`]:
//! every variant has an explicit arm and there is intentionally NO wildcard arm,
//! so adding a variant fails to compile until it is routed here.
//!
//! # Handler signature rule (T5)
//!
//! Router arms stay thin: each forwards to a `handle_*` method on `OpenCADStudio`.
//! - Payloads with **3 or fewer fields** are destructured at the router and passed
//!   as individual arguments.
//! - **Wide payloads** (more than 3 fields) are passed whole via
//!   `result @ Variant { .. }` and destructured inside the handler with `let-else`.
//! - **Or-pattern** arms (e.g. `Cancel | CancelForSpaceChange`) pass the enum itself
//!   so the handler can tell the cases apart with `matches!`.
//! - Return type follows the arm's control flow so the router's post-match focus
//!   bookkeeping runs exactly when it used to: `()` when the arm falls through,
//!   `Task<Message>` when every path diverges with `return`, and
//!   `Option<Task<Message>>` (`Some` = return, `None` = fall through) when the arm
//!   mixes both. `Relaunch`/`Dispatch` instead produce the `dispatched` task that
//!   the router assigns.
//!
//! Handler bodies are verbatim 1:1 moves of the original match arms (plus the
//! mechanical `let i = self.active_tab;` prologue).
//!
//! # Adding a variant (T1 exhaustiveness guide)
//!
//! There is intentionally NO wildcard arm in the router, so adding a
//! [`CmdResult`] variant fails to compile until it is routed here. To add one:
//! 1. add an explicit arm in `apply_cmd_result_inner` following the T5 rule;
//! 2. put the `handle_*` body in the owning file below (extend the `impl`
//!    block there — never inline a body in the router);
//! 3. if no file owns the new concern, extend this list and document the new
//!    file here.
//!
//! # Router-only exception (T6)
//!
//! Only the router (`apply_cmd_result` / `apply_cmd_result_inner`), flow and
//! lifecycle arms, group/table arms, mleader arms, and helpers with callers in
//! more than one domain file live in `mod.rs`: `merge_dependencies` (also
//! called from `app::update::dialog`), `restore_pre_cmd_tangent` (called from
//! every domain file), and `entity_at_typed_point` (called from
//! `utilities.rs`). Everything else lives in its domain file.
//!
//! # File ownership map
//!
//! - `utilities.rs` — generic pre-match helpers.
//! - `parameters.rs` — parametric parameters, named-parameter editor rows,
//!   dynamic dimensions, and the constraint-inference entry points
//!   (`apply_continuous_constraints`, `apply_inferred_constraints`) shared by
//!   the `constraint.rs` arms.
//! - `property_match.rs` — MATCHPROP/LAYMATCH arms (special-prop kernels live
//!   in `crate::entities::match_props`).
//! - `entity_commit.rs` — entity/dimension/hatch/block commit arms.
//! - `solid3d.rs` — extrude/thicken/presspull/revolve/sweep/loft/shell/boolean/slice.
//! - `viewport.rs` — MVIEW/layout/plot/zoom/print arms.
//! - `transform.rs` — MOVE/COPY/ALIGN/STRETCH arms.
//! - `clipboard.rs` — COPYCLIP/PASTECLIP/PASTEORIG/PASTEBLOCK arms,
//!   clipboard merge + xdict helpers; re-exports
//!   `remap_ext_subtree_reference` and `copy_to_clipboard_kernel`
//!   for `app::commands::blocks`.
//! - `modify.rs` — LENGTHEN/DIVIDE/MEASURE/PEDIT/JOIN/BREAK/HATCHEDIT arms +
//!   `apply_pedit_result`. (Entity BREAK itself delegates to
//!   `break_cmd::break_entity`; the DIMBREAK free helpers live in `dim_edit`.)
//! - `text_edit.rs` — MTEXT/TEXT edit-session arms (incl. DDEDIT).
//! - `constraint.rs` — parametric/geometric constraint arms (moved LAST:
//!   active development area).
//! - `dim_edit.rs` — DIMBREAK/DIMJOGLINE/DIMSPACE arms + `apply_dimspace`,
//!   `dimension_auto_spacing`, and the dimbreak free helpers
//!   (`DimBreakResult`, `wire_segments`, `segment_intersection_xy`,
//!   `break_object_handle`, `remove/write_dimension_break_data`,
//!   `break_reference`, `apply_dimbreak`).
//! - mleader arms + `apply_mleader_align`/`collect` helpers live in `mod.rs`
//!   (router-only exception).

use super::{Message, OpenCADStudio};
use crate::command::{CmdResult, SelectionEntity, StepInput};
use crate::entities::multileader_plane::{coordinates_of, dvec, vector};
use crate::entities::transform::WorkingPlane;
use document::Handle;
use iced::Task;

#[cfg(test)]
mod autolisp_tests;
pub(super) mod clipboard;
mod constraint;
pub(crate) mod dim_edit;
mod entity_commit;
#[cfg(test)]
mod fence_prompt_tests;
mod modify;
#[cfg(test)]
mod pedit_join_tests;
#[cfg(test)]
mod mtext_preview_tests;
#[cfg(test)]
mod typed_object_input_tests;
mod parameters;
mod property_match;
mod solid3d;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod typed_coordinate_tests;
mod text_edit;
mod transform;
mod utilities;
pub(in crate::app) use utilities::{quoted_words, unquote};
mod viewport;

pub(crate) use clipboard::{
    copy_to_clipboard_kernel, paste_entities_kernel, remap_ext_subtree_reference, remap_object,
    PasteSpace,
};
use crate::command::result::HostRequest;
use crate::command::result::DocumentEdit;

/// Whether the command a gathered set is handed to is meant to end with the
/// set selected.
fn leaves_objects_selected(command: &str) -> bool {
    let verb = command.split_whitespace().next().unwrap_or("");
    verb == crate::modules::draw::select::IMPLIED_PATH_DONE
        || matches!(verb, "_SELECT_DONE" | "SELECTSIMILAR")
}

impl OpenCADStudio {
    /// Applies one command result, then — when that result ended the active
    /// command — drops the selection. Editing tools (MOVE, COPY, ROTATE, …) and
    /// every other interactive command leave nothing selected once they finish,
    /// so a follow-up edit doesn't silently reuse the previous working set.
    ///
    /// `Relaunch`/`Dispatch` are excepted: they end the front-end command only
    /// to immediately start another and hand it a deliberate selection (the
    /// pick-first selector relaunching MOVE on the picked set works this way).
    /// A set handed to a command that is over at once (LIST, CHPROP) is dropped
    /// too, unless selecting is what the command does.
    /// Pure-selection commands (SELECTALL, QSELECT, …) run without an active
    /// command, so `was_active` is false and their selection is preserved.
    pub(super) fn apply_cmd_result(&mut self, mut result: CmdResult) -> Task<Message> {
        // A plugin command may show a dialog after a prompt. The dialog asks
        // now, so the prompt that was answered is not printed again.
        if self.result_depth == 0 && self.open_dialog_after_prompt(&result) {
            if let CmdResult::NeedPoint = result {
                result = CmdResult::NeedPointQuiet;
            }
        }
        // A plugin dialog goes with the command that opened it. The dialog
        // is a tool window, so it may be parked (not the active modal).
        let dialog_cmd_running = |app: &Self| {
            app.dialog_open(crate::app::ModalKind::PluginDialog)
                && app
                    .dialog_target_tab_index()
                    .and_then(|i| app.tabs.get(i))
                    .is_some_and(|t| t.active_cmd.is_some())
        };
        let dialog_tab_had_cmd = dialog_cmd_running(self);
        let task = self.apply_cmd_result_outer(result);
        if self.result_depth == 0 {
            if dialog_tab_had_cmd
                && self.dialog_open(crate::app::ModalKind::PluginDialog)
                && !dialog_cmd_running(self)
                && self.focus_dialog(crate::app::ModalKind::PluginDialog)
            {
                self.close_active_modal();
            }
            self.absorb_command_settings();
            self.ask_annotation_scale_after_first_point();
            self.open_surface_list_if_asked();
        }
        task
    }

    /// Open the dialog the active plugin command asks for in a step that keeps
    /// the command running. True when one opened.
    fn open_dialog_after_prompt(&mut self, result: &CmdResult) -> bool {
        let keeps_running = matches!(
            result,
            CmdResult::NeedPoint
                | CmdResult::Edit(DocumentEdit::CommitEntity(_) | DocumentEdit::CommitEntities(_))
        );
        if !keeps_running || self.dialog_open(crate::app::ModalKind::PluginDialog) {
            return false;
        }
        let tab = self.active_tab;
        let dialog = self.tabs[tab]
            .active_cmd
            .as_ref()
            .filter(|c| c.plugin_command().is_some())
            .and_then(|c| c.dialog_command())
            .and_then(|c| c.modal_dialog());
        let Some(dialog) = dialog else {
            return false;
        };
        self.open_plugin_dialog_on_tab(tab, dialog, None);
        true
    }

    /// Run a plugin command's deferred step (`CmdResult::PluginStep`) with
    /// tab `i` behind it, and return the step's result. The command is taken
    /// out of the tab meanwhile; a stand-in keeps the command run open.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn run_plugin_step(&mut self, i: usize) -> CmdResult {
        let Some(mut command) = self.tabs[i].active_cmd.take() else {
            return CmdResult::Cancel;
        };
        self.tabs[i].active_cmd = Some(Box::new(
            crate::app::plugin_host::PluginStepStandIn::of(command.as_ref()),
        ));
        let result = {
            let mut host = crate::app::plugin_host::HostSession::new(self, i);
            command
                .plugin_command_mut()
                .map_or(CmdResult::Cancel, |c| c.run_step(&mut host))
        };
        self.tabs[i].active_cmd = Some(command);
        result
    }

    /// A control event of the plugin dialog's command on tab `i`, with the tab
    /// behind it when the command takes one. Returns the dialog's answer and the
    /// panel updates the command buffered; `None` when the tab has no command.
    pub(crate) fn run_dialog_action(
        &mut self,
        i: usize,
        event: ocs_plugin_api::dialog::DialogEvent,
    ) -> Option<(
        ocs_plugin_api::dialog::DialogActionResponse,
        Vec<(
            String,
            std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>,
        )>,
    )> {
        let mut command = self.tabs.get_mut(i)?.active_cmd.take()?;
        #[cfg(not(target_arch = "wasm32"))]
        let hosted = if command.plugin_command().is_some_and(|c| c.is_plugin_command()) {
            self.tabs[i].active_cmd = Some(Box::new(
                crate::app::plugin_host::PluginStepStandIn::of(command.as_ref()),
            ));
            let mut host = crate::app::plugin_host::HostSession::new(self, i);
            command
                .plugin_command_mut()
                .and_then(|c| c.dialog_action_hosted(&mut host, event.clone()))
        } else {
            None
        };
        #[cfg(target_arch = "wasm32")]
        let hosted = None;
        let response = hosted.unwrap_or_else(|| {
            command.dialog_command_mut().map_or(
                ocs_plugin_api::dialog::DialogActionResponse::None,
                |c| c.on_dialog_action(event),
            )
        });
        let updates = command
            .plugin_command_mut()
            .map_or(Vec::new(), |c| c.take_pending_panel_updates());
        self.tabs[i].active_cmd = Some(command);
        Some((response, updates))
    }

    fn apply_cmd_result_outer(&mut self, mut result: CmdResult) -> Task<Message> {
        let i = self.active_tab;
        // Words queued behind a pause wait for the user's next input. A
        // queue that this result sets up (a script line with `\`) is not
        // answered by the same result.
        let pause_was_waiting = self.tabs[i].pending_pause_tokens.is_some();
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(result, CmdResult::PluginStep) {
            result = self.run_plugin_step(i);
            // A dialog the step opened (a routine's `start_dialog` after its
            // `getpoint`) shows now, not after the next input (#5214).
            if self.result_depth == 0 && self.open_dialog_after_prompt(&result) {
                if let CmdResult::NeedPoint = result {
                    result = CmdResult::NeedPointQuiet;
                }
            }
        }
        // Text a plugin command printed while the host served its step comes
        // before whatever the step's result adds to the command line.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut host = crate::app::plugin_host::HostSession::new(self, i);
            crate::plugin::external::with_manager(|mgr| mgr.replay_held_messages(&mut host));
        }
        // A constraint addition records the geometry its solve moved outside
        // the command's own list. Only the outermost result owns the record:
        // a handler that applies a follow-up result must not wipe it.
        let outermost = self.result_depth == 0;
        if outermost {
            self.tabs[i].scene.parametrics.constraint_network_moves.clear();
        }
        let panel_updates = self.tabs[i]
            .active_cmd
            .as_mut()
            .map(|c| c.plugin_command_mut().map_or(Vec::new(), |c| c.take_pending_panel_updates()))
            .unwrap_or_default();
        self.apply_panel_or_dialog_updates(panel_updates);
        if let CmdResult::ReturnPoint(pt) = result {
            self.tabs[i].scene.clear_preview_wire();
            if let Some(mut suspended) = self.tabs[i].suspended_cmd.take() {
                self.point_input.last_point = Some(pt);
                let next_res = suspended.on_point(pt);
                self.tabs[i].active_cmd = Some(suspended);
                result = next_res;
                #[cfg(not(target_arch = "wasm32"))]
                if matches!(result, CmdResult::PluginStep) {
                    result = self.run_plugin_step(i);
                }
            } else {
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.restore_pre_cmd_tangent();
                // MTP / M2P started from a hot grip: its midpoint places
                // the grip, through the same path as a typed point.
                if self.tabs[i].active_grip.is_some() {
                    self.point_input.last_point = Some(pt);
                    self.grip_edit.grip_point_override = Some(pt);
                    self.command_line.input.clear();
                    return self.on_command_submit();
                }
                return Task::none();
            }
        }
        let settings = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .and_then(|command| command.command_settings().and_then(|c| c.sketch_settings()));
        if let Some((sketch_type, increment, tolerance)) = settings {
            let tab = &mut self.tabs[self.active_tab];
            let changed = tab.scene.session.document.header.sketch_type != sketch_type
                || (tab.scene.session.document.header.sketch_increment - increment).abs() > f64::EPSILON
                || (tab.scene.session.document.header.sketch_tolerance - tolerance).abs() > f64::EPSILON;
            if changed {
                crate::io::set_sketch_settings(
                    &mut tab.scene.session.document,
                    sketch_type,
                    increment,
                    tolerance,
                );
                tab.dirty = true;
            }
        }
        let gap_tolerance = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_gap_tolerance()));
        if let Some(gap_tolerance) = gap_tolerance {
            if gap_tolerance != self.prefs.hatch_gap_tolerance {
                self.prefs.hatch_gap_tolerance = gap_tolerance;
                self.persist_settings_if_changed();
            }
        }
        let hatch_prefs = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_prefs()));
        if let Some(prefs) = hatch_prefs.filter(|prefs| *prefs != self.hatch_ui.hatch_prefs) {
            self.hatch_ui.hatch_prefs = prefs;
            self.persist_settings_if_changed();
        }
        let variable = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .and_then(|command| command.drawing_variable_update());
        // REVCLOUD's type choice (REVCLOUDCREATEMODE) and MEASUREGEOM's
        // Mode answer are profile settings.
        if self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .is_some_and(|command| matches!(command.name(), "REVCLOUD" | "MEASUREGEOM"))
        {
            self.save_config();
        }
        if let Some((name, value)) = variable {
            let tab = &mut self.tabs[self.active_tab];
            if crate::io::drawing_variable(&tab.scene.session.document, name).as_deref()
                != Some(value.as_str())
            {
                crate::io::set_drawing_variable(&mut tab.scene.session.document, name, &value);
                tab.dirty = true;
            }
        }
        let mline_settings = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()
            .and_then(|command| command.command_settings().and_then(|c| c.mline_settings()));
        if let Some((scale, justification, style_name, style_handle)) = mline_settings {
            let tab = &mut self.tabs[self.active_tab];
            let header = &mut tab.scene.session.document.header;
            let style_handle = style_handle.unwrap_or(document::Handle::NULL);
            let changed = (header.multiline_scale - scale).abs() > f64::EPSILON
                || header.multiline_justification != justification
                || !header.multiline_style.eq_ignore_ascii_case(&style_name)
                || header.current_multiline_style_handle != style_handle;
            if changed {
                header.multiline_scale = scale;
                header.multiline_justification = justification;
                header.multiline_style = style_name;
                header.current_multiline_style_handle = style_handle;
                tab.dirty = true;
            }
        }
        let was_active = self.tabs[self.active_tab].active_cmd.is_some();
        // The set gathered for a command, which may be done as soon as it is
        // handed over (LIST, CHPROP, DRAWORDER).
        let handed_over = match &result {
            CmdResult::Relaunch(command, handles) if !leaves_objects_selected(command) => {
                Some(handles.clone())
            }
            _ => None,
        };
        let preserve_selection = matches!(
            &result,
            CmdResult::Relaunch(..)
                | CmdResult::Dispatch(..)
                | CmdResult::Script(..)
                // A picked path hands its set on through the selection step
                // it completes, which decides what stays selected.
                | CmdResult::SelectByPath { .. }
                | CmdResult::Request(HostRequest::QSelectSample { .. })
                | CmdResult::Request(HostRequest::FilterSample { .. })
                | CmdResult::Request(HostRequest::MultiPlotFramePick(..))
                | CmdResult::Request(HostRequest::MultiPlotWindowPick(..))
                | CmdResult::Edit(DocumentEdit::SolidEdgeBlend { .. })
                | CmdResult::Edit(DocumentEdit::SolidSubtract { .. })
                | CmdResult::Edit(DocumentEdit::SliceEntities { .. })
                | CmdResult::Edit(DocumentEdit::SliceSurfaceEntities { .. })
                // An array arrow keeps the array selected for the next arrow.
                | CmdResult::Edit(DocumentEdit::EditAssocArray { .. })
                // A parameter grip keeps its references selected, as other grips do.
                | CmdResult::Edit(DocumentEdit::EvaluateBlockParameter { insert: Some(_), .. })
        );
        let started_on = self.active_tab;
        self.result_depth += 1;
        let task = self.apply_cmd_result_inner(result);
        self.result_depth -= 1;
        // An unwinding panic skips the decrement, but nothing here catches
        // it: the process ends instead of applying another result with the
        // counter left high.
        if outermost {
            self.report_pending_network_moves(i);
            #[cfg(not(target_arch = "wasm32"))]
            self.sync_plugin_drafting_base(self.active_tab);
        }
        let i = self.active_tab;
        // A typed `<angle` does not outlive the command it was typed in.
        if self.tabs[i].active_cmd.is_none() {
            self.keys.angle_override = None;
        }
        // A transparent zoom that just finished hands control back to the
        // command it interrupted before the "command ended" bookkeeping below.
        self.resume_transparent_parent(i);
        // A path's preview highlights go with the path (Enter, Esc, the
        // command ending); a box still being drawn keeps its own.
        if self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.selection_options().and_then(|c| c.selection_path()))
            .is_none()
            && self.tabs[i]
                .scene
                .selection
                .borrow()
                .gesture
                .box_anchor
                .is_none()
        {
            self.tabs[i].scene.set_box_hover_highlights(&[]);
        }
        if self.table_edit_ui.table_cell_editor.is_some()
            && self.field_dialogs.field_dialog.is_some()
            && self.tabs[i].active_cmd.is_none()
        {
            self.refresh_table_cell_picture();
        }
        let mut preview_hidden = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|command| command.preview_extras().map_or(&[][..], |c| c.preview_hidden_handles()).to_vec())
            .unwrap_or_default();
        if let Some(cell) = self
            .table_edit_ui.table_cell_editor
            .as_ref()
            .filter(|c| c.tab_id == self.tabs[i].id)
        {
            preview_hidden.push(cell.handle);
        }
        self.tabs[i]
            .scene
            .set_command_preview_hidden(&preview_hidden);
        // The command the set was handed to is over, and nothing it opened
        // still works on the set.
        let hand_over_done = i == started_on
            && self.active_modal.is_none()
            && self.mtext_editor.is_none()
            && self.text_inline.is_none()
            && handed_over.is_some_and(|handles| {
                let selected = &self.tabs[i].scene.session.selection_set.selected;
                selected.len() == handles.len() && handles.iter().all(|h| selected.contains(h))
            });
        if was_active
            && (!preserve_selection || hand_over_done)
            && self.table_edit_ui.table_cell_editor.is_none()
            && self.tabs[i].active_cmd.is_none()
            && !self.tabs[i].scene.session.selection_set.selected.is_empty()
        {
            // Remember the working set for the "Previous" selection keyword
            // (#426) before dropping it.
            self.tabs[i].prev_selection = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
            self.tabs[i].scene.session.deselect_all();
            self.refresh_properties();
        }
        // A command just ended (any terminal result) — if it was the draw
        // command an ADDSELECTED launched, revert the template-property override
        // so CLAYER / CECOLOR / … are left unchanged (#239). No-op otherwise.
        if was_active && self.tabs[i].active_cmd.is_none() {
            self.tabs[i].scene.set_hover_highlight(None);
            self.command_line.set_step_options(Vec::new());
            self.command_line.clear_contextual_suggestions();
            self.restore_add_selected_defaults();
            self.tabs[i].pending_pause_tokens = None;
        }
        let task = if pause_was_waiting
            && self.tabs[i].active_cmd.is_some()
            && self.tabs[i].pending_pause_tokens.is_some()
        {
            let drain_task = self.drain_pending_pause_tokens(i);
            Task::batch([task, drain_task])
        } else {
            task
        };
        // A routine waiting on a pause goes on once the user answered it (no
        // pause left waiting) or the command ended (#5218).
        #[cfg(not(target_arch = "wasm32"))]
        if self.tabs[i].after_pause.is_some()
            && self.tabs[i].pending_pause_tokens.is_none()
            // TEXT hands over to its editor for every line and goes on after it.
            && self.text_inline.is_none()
            && (pause_was_waiting || self.tabs[i].active_cmd.is_none())
            && crate::plugin::external::manager_free()
        {
            if let Some(line) = self.tabs[i].after_pause.take() {
                crate::plugin::try_dispatch(self, i, &line);
            }
        }
        // A macro waiting at a pause goes on after the user's input.
        if std::mem::take(&mut self.scripts.waits_for_user) {
            task.chain(Task::done(Message::Script(
                crate::ui::messages::ScriptMsg::Pump,
            )))
        } else {
            task
        }
    }

    /// Resolve the cell under `click` on table `handle` (or any table in the drawing
    /// if `handle` is `Handle::NULL`), arm the cell indicator, and launch the cell
    /// editor unless the cell's content is locked. Shared by the double-click shortcut
    /// and the TABLEDIT point pick so both agree on grid coordinates and editor setup.
    pub(crate) fn begin_table_cell_edit(
        &mut self,
        i: usize,
        handle: document::Handle,
        click: glam::DVec3,
    ) -> crate::modules::annotate::table_cmd::TableCellEditStart {
        use crate::modules::annotate::table_cmd::{table_cell_at, TableCellEditStart};
        let target = if handle != document::Handle::NULL {
            self.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .and_then(|entity| match entity {
                    document::EntityType::Table(table) => Some((handle, table.clone())),
                    _ => None,
                })
        } else {
            // Find all tables whose grid contains `click`.
            // Iterating document.entities() visits entities in draw order;
            // taking the last match selects the table on top if they overlap.
            let mut matched = None;
            for entity in self.tabs[i].scene.session.document.entities() {
                if let document::EntityType::Table(table) = entity {
                    let h = table.common.handle;
                    let style = table.table_style_handle.and_then(|style_handle| {
                        self.tabs[i]
                            .scene
                            .session.document
                            .objects
                            .get(&style_handle)
                            .and_then(|object| match object {
                                document::objects::ObjectType::TableStyle(style) => Some(&**style),
                                _ => None,
                            })
                    });
                    if table_cell_at(table, style, click).is_some() {
                        matched = Some((h, table.clone()));
                    }
                }
            }
            matched
        };
        let Some((handle, table)) = target else {
            return TableCellEditStart::NoCell;
        };
        let style = table.table_style_handle.and_then(|style_handle| {
            self.tabs[i]
                .scene
                .session.document
                .objects
                .get(&style_handle)
                .and_then(|object| match object {
                    document::objects::ObjectType::TableStyle(style) => Some(&**style),
                    _ => None,
                })
        });
        let Some(hit) = table_cell_at(&table, style, click) else {
            return TableCellEditStart::NoCell;
        };
        // Arm the Properties cell indicator whether or not the cell turns
        // out to be editable (matches the double-click behavior).
        let index = hit.index(&table);
        self.tabs[i].properties.prop_vertex = index;
        self.tabs[i].properties.prop_vertex_indicator_active = true;
        crate::entities::table::set_prop_current_cell(index);
        self.refresh_properties();
        if hit.locked {
            return TableCellEditStart::LockedCell;
        }
        if !self.script_answers() && !self.table_edit_ui.table_edit_command_line {
            return if self.open_table_cell_editor(handle, hit.row, hit.column) {
                TableCellEditStart::Started
            } else {
                TableCellEditStart::LockedCell
            };
        }
        let command = crate::modules::annotate::table_cmd::TableCellEditCommand::new(
            handle, &table, hit.row, hit.column,
        );
        self.command_line
            .push_info(&crate::command::CadCommand::prompt(&command));
        self.tabs[i].active_cmd = Some(Box::new(command));
        TableCellEditStart::Started
    }

    /// Reports a refused command-line value and shows the prompt again.
    fn reprompt_active_command(&mut self, i: usize, message: &str) {
        self.command_line.push_error(message);
        if let Some(prompt) = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|command| command.prompt())
        {
            self.command_line.push_info(&prompt);
        }
    }

    /// Bring back the command a transparent zoom parked, once the zoom is
    /// over (no command active any more). No-op otherwise.
    pub(in crate::app) fn resume_transparent_parent(&mut self, i: usize) {
        // 'QSELECT / 'FILTER hand the command back when their dialog closes.
        if !self.tabs[i].transparent_resume || self.selection_ui.transparent_select.is_some() {
            return;
        }
        if self.tabs[i].active_cmd.is_some() {
            // The transparent prompt is still up (or the parent was already
            // restored by a Cancel).
            if self.tabs[i].suspended_cmd.is_none() {
                self.tabs[i].transparent_resume = false;
            }
            return;
        }
        self.tabs[i].transparent_resume = false;
        let Some(parent) = self.tabs[i].suspended_cmd.take() else {
            return;
        };
        self.tabs[i].active_cmd = Some(parent);
        let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        if let Some(p) = prompt {
            self.command_line.push_info(&p);
        }
        let opts = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.options())
            .unwrap_or_default();
        self.command_line.set_step_options(opts);
        self.refresh_active_cmd_preview(i);
    }

    pub(in crate::app) fn start_mtp_modifier(&mut self, i: usize) {
        if self.tabs[i].suspended_cmd.is_some() {
            return;
        }
        let parent = self.tabs[i].active_cmd.take();
        self.tabs[i].suspended_cmd = parent;
        self.tabs[i].scene.clear_preview_wire();
        let cmd = crate::command::Mid2PointCommand::new();
        let prompt = crate::command::CadCommand::prompt(&cmd);
        self.tabs[i].active_cmd = Some(Box::new(cmd));
        self.command_line.push_info(&prompt);
        self.command_line.set_step_options(Vec::new());
        self.refresh_active_cmd_preview(i);
    }

    pub(in crate::app) fn start_from_modifier(&mut self, i: usize) {
        // There is only one parking slot; never overwrite an existing parent.
        if self.tabs[i].suspended_cmd.is_some() {
            return;
        }
        let parent = self.tabs[i].active_cmd.take();
        self.tabs[i].suspended_cmd = parent;
        self.tabs[i].scene.clear_preview_wire();
        let cmd = crate::command::FromPointCommand::new(self.point_input.last_point);
        let prompt = crate::command::CadCommand::prompt(&cmd);
        self.tabs[i].active_cmd = Some(Box::new(cmd));
        self.command_line.push_info(&prompt);
        self.command_line.set_step_options(Vec::new());
        self.sync_dyn_fields();
        self.refresh_active_cmd_preview(i);
    }

    pub(in crate::app) fn start_point_filter_modifier(
        &mut self,
        i: usize,
        filter: crate::command::PointFilter,
    ) {
        if self.tabs[i].suspended_cmd.is_some() {
            return;
        }
        let parent = self.tabs[i].active_cmd.take();
        self.tabs[i].suspended_cmd = parent;
        self.tabs[i].scene.clear_preview_wire();
        let cmd = crate::command::PointFilterCommand::new(filter, self.point_input.last_point);
        let prompt = crate::command::CadCommand::prompt(&cmd);
        self.tabs[i].active_cmd = Some(Box::new(cmd));
        self.push_ucs_to_cmd(i);
        self.command_line.push_info(&prompt);
        self.command_line.set_step_options(Vec::new());
        self.sync_dyn_fields();
        self.refresh_active_cmd_preview(i);
    }

    pub(in crate::app) fn start_tracking_modifier(&mut self, i: usize) {
        if self.tabs[i].suspended_cmd.is_some() {
            return;
        }
        let parent = self.tabs[i].active_cmd.take();
        self.tabs[i].suspended_cmd = parent;
        self.tabs[i].scene.clear_preview_wire();
        let cmd = crate::command::TrackingCommand::new(self.point_input.last_point);
        let prompt = crate::command::CadCommand::prompt(&cmd);
        self.tabs[i].active_cmd = Some(Box::new(cmd));
        self.push_ucs_to_cmd(i);
        self.command_line.push_info(&prompt);
        self.command_line.set_step_options(Vec::new());
        self.sync_dyn_fields();
        self.refresh_active_cmd_preview(i);
    }

    /// `TT` at a point prompt: park the command and ask for one temporary
    /// tracking point. The point is acquired by `AcquireTrackingPoint`, then
    /// the parked command resumes with its prompt unchanged.
    pub(in crate::app) fn start_temporary_tracking_modifier(&mut self, i: usize) {
        if self.tabs[i].suspended_cmd.is_some() {
            return;
        }
        let parent = self.tabs[i].active_cmd.take();
        self.tabs[i].suspended_cmd = parent;
        self.tabs[i].scene.clear_preview_wire();
        let cmd = crate::command::TemporaryTrackingCommand;
        let prompt = crate::command::CadCommand::prompt(&cmd);
        self.tabs[i].active_cmd = Some(Box::new(cmd));
        self.command_line.push_info(&prompt);
        self.command_line.set_step_options(Vec::new());
        self.refresh_active_cmd_preview(i);
    }

    /// What a typed `@` measures from: the last point, which for the first
    /// point of a command is the last one entered by the command before it.
    pub(in crate::app) fn relative_input_base(&self, i: usize) -> Option<glam::DVec3> {
        self.tabs[i]
            .active_cmd
            .as_ref()
            .filter(|c| matches!(c.name(), "FROM" | "TRACKING"))
            .and_then(|c| c.point_step_details().and_then(|cap| cap.resolved_anchor()))
            .or(self.point_input.last_point)
            .or_else(|| self.pending_anchor(i))
            .or_else(|| self.last_entered_point(i))
    }

    /// The last point of the commands before the running one, if they took it
    /// in this drawing.
    pub(in crate::app) fn last_entered_point(&self, i: usize) -> Option<glam::DVec3> {
        self.point_input
            .last_entered_point
            .filter(|(drawing, _)| {
                *drawing == (self.tabs[i].id, self.tabs[i].document_generation)
            })
            .map(|(_, point)| point)
    }

    /// The provisional click of a deferred pick the active command holds,
    /// which typed input measures from while there is no last point (#4808).
    pub(in crate::app) fn pending_anchor(&self, i: usize) -> Option<glam::DVec3> {
        self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|c| c.point_step_details().and_then(|cap| cap.pending_anchor()))
    }

    /// Apply a command replacement without deleting the edited object: it
    /// lives on as its first piece of the same type, so groups, dimensions
    /// and hatches keep their object when an edit splits it. The other pieces,
    /// and an object of another type, are new objects.
    pub(in crate::app) fn replace_command_entity(
        &mut self,
        tab: usize,
        handle: Handle,
        mut entities: Vec<document::EntityType>,
    ) -> Vec<Handle> {
        let original = self.tabs[tab]
            .scene
            .session.document
            .get_entity(handle)
            .map(|original| {
                (
                    std::mem::discriminant(original),
                    original.common().owner_handle,
                )
            });
        let kept = original.and_then(|(kind, _)| {
            entities
                .iter()
                .position(|entity| std::mem::discriminant(entity) == kind)
        });
        let edited = kept.map(|at| (at, entities.remove(at)));
        let mut handles: Vec<Handle> = entities
            .into_iter()
            .map(|mut entity| {
                entity.common_mut().handle = Handle::NULL;
                if let Some((_, owner)) = original {
                    entity.common_mut().owner_handle = owner;
                }
                self.tabs[tab].scene.add_entity(entity)
            })
            .collect();
        if let Some((at, mut entity)) = edited {
            entity.common_mut().handle = handle;
            handles.insert(at, handle);
            if handles.len() > 1 {
                // The new pieces join the hatch boundaries of the original
                // while it is still whole.
                self.tabs[tab].scene.split_hatch_source(handle, &handles);
            }
            // Scene::update_entity also retains the live owning block and
            // refreshes dependent render caches without erase notifications.
            self.tabs[tab].scene.parametrics.edit_cuts_ends =
                self.tabs[tab].active_cmd.as_ref().is_some_and(|command| {
                    matches!(
                        command.name(),
                        "FILLET" | "CHAMFER" | "TRIM" | "EXTEND" | "BREAK" | "BREAKATPOINT" | "JOIN"
                    )
                });
            if !self.tabs[tab].scene.update_entity(entity) {
                handles.remove(at);
            }
            self.tabs[tab].scene.parametrics.edit_cuts_ends = false;
        } else {
            // Hand the hatch associations over before the original goes.
            self.tabs[tab].scene.split_hatch_source(handle, &handles);
            self.tabs[tab].scene.erase_entities(&[handle]);
        }
        for &updated in &handles {
            if matches!(
                self.tabs[tab].scene.session.document.get_entity(updated),
                Some(document::EntityType::Dimension(_))
            ) {
                self.tabs[tab].scene.invalidate_dim_block_recorded(updated);
            }
        }
        handles
    }

    fn apply_cmd_result_inner(&mut self, result: CmdResult) -> Task<Message> {
        let i = self.active_tab;
        if let Some(bind) = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.nested_copy().and_then(|c| c.nested_copy_bind_setting()))
        {
            if self.prefs.ncopy_bind != bind {
                self.prefs.ncopy_bind = bind;
                self.persist_settings_if_changed();
            }
        }
        let preserve_commit_style = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.commit_preferences().is_some_and(|c| c.preserve_commit_style()));
        let preserve_commit_layer = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.commit_preferences().is_some_and(|c| c.preserve_commit_layer()));
        // Task produced by a command the arm dispatches; it must reach the
        // runtime or messages such as a chosen render mode are dropped.
        let mut dispatched = Task::none();
        // SELECT, or a path picked from a clicked box, leaves a plain
        // selection behind.
        let mut selection_left = false;
        match result {
            CmdResult::Request(HostRequest::QSelectSample {
                state,
                tab_id,
                handle,
            }) => {
                self.finish_qselect_sample(*state, tab_id, handle);
            }
            CmdResult::Request(HostRequest::FilterSample {
                state,
                tab_id,
                handle,
            }) => {
                self.finish_filter_sample(*state, tab_id, handle);
            }
            CmdResult::Request(HostRequest::QuickCalcPick(value)) => {
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.tabs[i].scene.clear_preview_wire();
                self.restore_pre_cmd_tangent();
                dispatched = Task::done(Message::QuickCalc(
                    crate::ui::window::quick_calc::QuickCalcMsg::Picked(value),
                ));
            }
            CmdResult::Request(HostRequest::TableTemplatePick(handle)) => self.table_template_pick_done(handle),
            CmdResult::Request(HostRequest::MultiPlotFramePick(handle)) => self.finish_multiplot_frame_pick(handle),
            CmdResult::Request(HostRequest::MultiPlotWindowPick(corners)) => self.finish_multiplot_window_pick(corners),
            CmdResult::Request(HostRequest::DropMenu { handles, base, dest }) => {
                dispatched = self.open_drop_menu(handles, base, dest);
            }
            CmdResult::Edit(DocumentEdit::SetLayerOn { layer, on }) => self.set_layer_on_from_command(i, &layer, on),
            CmdResult::Edit(DocumentEdit::HideXrefLayer(layer)) => {
                self.handle_done();
                self.set_layer_on_from_command(i, &layer, false);
            }
            CmdResult::Edit(DocumentEdit::UnloadReference(key)) => {
                self.handle_done();
                self.unload_picked_reference(key);
            }
            CmdResult::Request(HostRequest::OpenTxt2MtxtSettings) => self.open_txt2mtxt_settings(),
            CmdResult::Request(HostRequest::OpenMatchPropSettings(src)) => self.open_matchprop_settings(src),
            CmdResult::Request(HostRequest::OpenAutoConstrainSettings) => {
                self.handle_open_auto_constrain_settings();
            }
            // Resolved by `apply_cmd_result_outer` before it gets here.
            CmdResult::PluginStep => {}
            CmdResult::NeedPoint => {
                if let Some(task) = self.handle_need_point() {
                    return task;
                }
            }
            CmdResult::AcquireTrackingPoint(pt) => {
                self.snapper.acquire_temporary_tracking_point(pt);
                self.handle_done();
            }
            CmdResult::Preview(wire) => {
                self.handle_preview(wire);
            }
            CmdResult::InterimWire(wire) => {
                self.handle_interim_wire(wire);
            }
            CmdResult::Edit(DocumentEdit::CommitEntity(entity)) => {
                if let Some(task) = self.handle_commit_entity(entity, preserve_commit_layer) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::CommitEntities(entities)) => {
                if let Some(task) = self.handle_commit_entities(
                    entities,
                    preserve_commit_style,
                    preserve_commit_layer,
                ) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(entities)) => {
                self.handle_commit_entities_and_exit(
                    entities,
                    preserve_commit_style,
                    preserve_commit_layer,
                );
            }
            CmdResult::Edit(DocumentEdit::CommitEntitiesAndReport(entities, message)) => {
                self.handle_commit_entities_and_exit(
                    entities,
                    preserve_commit_style,
                    preserve_commit_layer,
                );
                self.command_line.push_output(&message);
            }
            CmdResult::Edit(DocumentEdit::MviewCreate {
                viewport,
                preserve_view,
            }) => {
                self.handle_mview_create(viewport, preserve_view, None, false);
            }
            CmdResult::Edit(DocumentEdit::MviewPlace {
                viewport,
                scale,
                lock,
            }) => {
                self.handle_mview_create(viewport, true, scale, lock);
            }
            CmdResult::Edit(DocumentEdit::MviewCreateClipped {
                boundary,
                boundary_handle,
                target,
            }) => {
                if !target.is_null() {
                    self.handle_vpclip(target, boundary, boundary_handle);
                } else if let Some(task) =
                    self.handle_mview_create_clipped(boundary, boundary_handle)
                {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::WipeoutFromPolyline {
                handle,
                erase_source,
            }) => {
                if let Some(task) = self.handle_wipeout_from_polyline(handle, erase_source) {
                    return task;
                }
            }
            CmdResult::Request(HostRequest::MviewSwitchLayout(layout)) => return self.handle_mview_switch_layout(layout),
            CmdResult::Request(HostRequest::MviewCancelToLayout(layout)) => {
                return self.handle_mview_cancel_to_layout(layout)
            }
            CmdResult::Request(HostRequest::MviewPlaceOnLayout { layout, view }) => {
                return self.handle_mview_place_on_layout(layout, *view)
            }
            CmdResult::Request(HostRequest::PlanSheets(request)) => {
                self.plan_sheets_make(i, &request)
            }
            CmdResult::Request(HostRequest::MviewBackToModel { first_open }) => {
                if first_open {
                    let scene = &mut self.tabs[i].scene;
                    let layout = scene.session.current_layout.clone();
                    scene.add_layout_default_viewport(&layout);
                }
                return self.handle_mview_cancel_to_layout("Model".to_string());
            }
            CmdResult::Edit(DocumentEdit::TransformSelected(handles, transform)) => {
                if let Some(task) = self.handle_transform_selected(handles, transform, false) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::TransformSelectedContinue(handles, transform)) => {
                if let Some(task) = self.handle_transform_selected(handles, transform, true) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::MoveLayerCopies(handles, delta)) => {
                let i = self.active_tab;
                // Copy + layer + placement share the snapshot taken before copying.
                self.tabs[i].scene.transform_entities(
                    &handles,
                    &crate::command::EntityTransform::Translate(delta),
                );
                self.tabs[i].dirty = true;
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.refresh_properties();
            }
            CmdResult::Edit(DocumentEdit::CopySelected(handles, transform)) => {
                // Every further copy is placed from the base point, so ortho,
                // polar and a typed distance measure from it, not from the
                // copy just made (#3519).
                let i = self.active_tab;
                if let Some(base) = self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .and_then(|c| c.point_step_details().and_then(|cap| cap.resolved_anchor()))
                {
                    self.point_input.last_point = Some(base);
                    // The dynamic input boxes measure from the base too: the
                    // point path anchored them on the copy just placed.
                    self.sync_dyn_fields();
                }
                if let Some(task) = self.handle_copy_selected(handles, transform) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::CopySelectedAndExit(handles, transform)) => {
                if let Some(task) = self.handle_copy_selected(handles, transform) {
                    return task;
                }
                let i = self.active_tab;
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.tabs[i].scene.clear_preview_wire();
                self.restore_pre_cmd_tangent();
                self.refresh_properties();
            }
            CmdResult::Request(HostRequest::CopyToClipboard { handles, base }) => {
                self.handle_copy_to_clipboard(handles, base);
            }
            CmdResult::Edit(DocumentEdit::CommitAndExit(entity)) => {
                if let Some(task) = self.handle_commit_and_exit(entity, preserve_commit_layer) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::CommitAndReport(entity, message)) => {
                let task = self.handle_commit_and_exit(entity, preserve_commit_layer);
                self.command_line.push_output(&message);
                if let Some(task) = task {
                    return task;
                }
            }
            result @ CmdResult::Edit(DocumentEdit::CommitDimension { .. }) => {
                if let Some(task) = self.handle_commit_dimension(result) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::CommitDimensionsAndExit(dimensions)) => {
                self.handle_commit_dimensions_and_exit(dimensions);
            }
            CmdResult::Request(HostRequest::SetQuickDimensionSnapPriority(priority)) => {
                self.handle_set_quick_dimension_snap_priority(priority);
            }
            CmdResult::Edit(DocumentEdit::AlignMLeaders {
                handles,
                reference,
                mode,
                spacing,
                from,
                to,
            }) => {
                self.handle_align_mleaders(handles, reference, mode, spacing, from, to);
            }
            CmdResult::Edit(DocumentEdit::CollectMLeaders {
                handles,
                point,
                layout,
            }) => {
                self.handle_collect_mleaders(handles, point, layout);
            }
            result @ CmdResult::Edit(DocumentEdit::CommitSolid { .. }) => {
                self.handle_commit_solid(result);
            }
            CmdResult::Edit(DocumentEdit::CommitAndEditText(entity)) => {
                if let Some(task) = self.handle_commit_and_edit_text(entity) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::CommitManyAndEditText {
                entities,
                edit_index,
                open_editor,
            }) => {
                if let Some(task) =
                    self.handle_commit_many_and_edit_text(entities, edit_index, open_editor)
                {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::CreateBlock {
                handles,
                name,
                base,
            }) => {
                if let Some(task) = self.handle_create_block(handles, name, base) {
                    return task;
                }
            }
            result @ CmdResult::Edit(DocumentEdit::SetBlockParameterGrips { .. }) => {
                return self.set_block_parameter_grips(result);
            }
            result @ CmdResult::Edit(DocumentEdit::SetBlockConstruction { .. }) => {
                return self.set_block_construction(result);
            }
            result @ CmdResult::Edit(DocumentEdit::EditBlockAuthoring { .. }) => {
                return self.handle_authoring_edit(result);
            }
            CmdResult::Request(HostRequest::SetBlockActionBars {
                document,
                definition,
                mode,
                parameters,
            }) => {
                return self.set_action_bars(document, definition, mode, parameters);
            }
            result @ CmdResult::Edit(DocumentEdit::AlignBlockReference { .. }) => {
                return self.handle_block_alignment(result);
            }
            result @ (CmdResult::Edit(DocumentEdit::PlaceBlockAction { .. })
            | CmdResult::Edit(DocumentEdit::EditBlockActionSet { .. })
            | CmdResult::Edit(DocumentEdit::AssociateBlockAction { .. })
            | CmdResult::Edit(DocumentEdit::EvaluateBlockParameter { .. })) => {
                return self.handle_block_action_result(result);
            }
            result @ CmdResult::Edit(DocumentEdit::PlaceBlockSingleParameter { .. }) => {
                return self.handle_place_block_single_parameter(result);
            }
            CmdResult::Request(HostRequest::OpenBlockLookupTable {
                document,
                definition,
                name,
            }) => {
                return self.open_lookup_table_from_action(document, definition, name);
            }
            result @ CmdResult::Edit(DocumentEdit::PlaceBlockOrientationParameter { .. }) => {
                return self.handle_place_block_orientation_parameter(result);
            }
            result @ CmdResult::Edit(DocumentEdit::PlaceBlockDistanceParameter { .. }) => {
                return self.handle_place_block_distance_parameter(result);
            }
            result @ CmdResult::Edit(DocumentEdit::PlaceBlockPointParameter { .. }) => {
                return self.handle_place_block_point_parameter(result);
            }
            CmdResult::Edit(DocumentEdit::PlaceBlockVisibilityParameter {
                document_id,
                definition,
                location,
            }) => {
                return self.handle_place_block_visibility_parameter(
                    document_id,
                    definition,
                    location,
                );
            }
            CmdResult::Edit(DocumentEdit::CreateBlockWithOptions { options }) => {
                if let Some(task) = self.handle_create_block_with_options(options) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::CommitHatch(hatch)) => {
                self.handle_commit_hatch(hatch);
            }
            CmdResult::Edit(DocumentEdit::CommitStyledHatch {
                hatch,
                color,
                transparency,
            }) => {
                self.handle_commit_styled_hatch(hatch, color, transparency);
            }
            CmdResult::Edit(DocumentEdit::CommitHatchWithBoundaries {
                hatch,
                boundaries,
                entity_style,
            }) => {
                self.handle_commit_hatch_with_boundaries(hatch, boundaries, entity_style);
            }
            CmdResult::Request(HostRequest::ShowHatchPanel) => {
                self.hatch_ui.hatch_panel_shown = true;
                self.hatch_reprompt();
            }
            CmdResult::Request(HostRequest::HatchBoundaryMissed(lead)) => self.hatch_boundary_missed(lead),
            CmdResult::Request(HostRequest::HatchCloseGap) => return self.hatch_close_gap(),
            CmdResult::Request(HostRequest::HatchReopenGap(changed)) => {
                return self.hatch_reopen_gap(changed)
            }
            CmdResult::Request(HostRequest::HatchInherit(handle)) => self.hatch_inherit(handle),
            CmdResult::Edit(DocumentEdit::CommitHatchContinue {
                hatch,
                entity_style,
                message,
            }) => {
                self.handle_commit_hatch_continue(hatch, entity_style, message);
            }
            CmdResult::Edit(DocumentEdit::CommitHatches {
                hatches,
                entity_style,
            }) => {
                self.handle_commit_hatches(hatches, entity_style);
            }
            CmdResult::Edit(DocumentEdit::BatchCopy(handles, transforms)) => {
                if let Some(task) = self.handle_batch_copy(handles, transforms) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::AssocArray {
                handles,
                spec,
                base_point,
            }) => {
                self.handle_assoc_array(handles, spec, base_point);
            }
            CmdResult::Edit(DocumentEdit::ReplaceMany(replacements, additions)) => {
                if let Some(task) = self.handle_replace_many(replacements, additions) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::ReplaceManyContinue(replacements)) => {
                if let Some(task) = self.handle_replace_many_continue(replacements) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::XClip { inserts, action }) => {
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.apply_xclip(i, inserts, action);
            }
            CmdResult::Request(HostRequest::OpenPdfImportSettings) => self.open_pdf_import_settings(),
            CmdResult::Request(HostRequest::PdfPassword {
                path,
                input,
                stage,
                remembered,
                attach,
            }) => return self.handle_pdf_password(path, input, stage, remembered, attach),
            CmdResult::Edit(DocumentEdit::DgnImport(request)) => {
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                return self.run_dgn_import(i, request);
            }
            CmdResult::Edit(DocumentEdit::PdfImportFile(import)) => {
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                return self.run_pdf_import(
                    i,
                    crate::app::commands::pdf_import::PdfImportSource::File(import),
                );
            }
            CmdResult::Request(HostRequest::ReadPdfForImport(path)) => {
                let read = self.read_pdf_for_import_prompt(i, path);
                return match self.handle_need_point() {
                    Some(task) => Task::batch([read, task]),
                    None => read,
                };
            }
            CmdResult::Request(HostRequest::ReadDgnForImport(path)) => {
                let read = self.read_dgn_for_import_prompt(i, path);
                return match self.handle_need_point() {
                    Some(task) => Task::batch([read, task]),
                    None => read,
                };
            }
            CmdResult::Request(HostRequest::ReadPointCloud(path, sender)) => {
                let read = self.read_point_cloud_for_prompt(i, path, sender);
                return match self.handle_need_point() {
                    Some(task) => Task::batch([read, task]),
                    None => read,
                };
            }
            CmdResult::Edit(DocumentEdit::AttachPointCloud { placement, message }) => {
                let label = self.history_label_from_active_cmd(i, "POINTCLOUDATTACH");
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.command_line.push_output(&message);
                self.restore_pre_cmd_tangent();
                return self.attach_point_cloud(i, label, placement);
            }
            CmdResult::Edit(DocumentEdit::AttachPdfPages {
                kind,
                path,
                pages,
                auto_place,
            }) => {
                let label = self.history_label_from_active_cmd(i, "PDFATTACH");
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                let placed = self.attach_pdf_pages(i, label, kind, &path, pages, auto_place);
                self.restore_pre_cmd_tangent();
                return placed;
            }
            CmdResult::Edit(DocumentEdit::PdfImport(request)) => {
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                return self.run_pdf_import(
                    i,
                    crate::app::commands::pdf_import::PdfImportSource::Underlay(request),
                );
            }
            CmdResult::Edit(DocumentEdit::UpdateEntityAndFinish { handle, entity }) => {
                if let Some(task) = self.handle_update_entity_and_finish(handle, entity) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::UpdateEntityAndReport {
                handle,
                entity,
                message,
            }) => {
                let task = self.handle_update_entity_and_finish(handle, entity);
                self.command_line.push_output(&message);
                if let Some(task) = task {
                    return task;
                }
            }
            result @ CmdResult::Edit(DocumentEdit::AddParametricConstraint { .. }) => {
                if let Some(task) = self.handle_add_parametric_constraint(result) {
                    return task;
                }
            }
            result @ CmdResult::Edit(DocumentEdit::AddEqualConstraint { .. }) => {
                if let Some(task) = self.handle_add_equal_constraint(result) {
                    return task;
                }
            }
            CmdResult::Request(HostRequest::CheckConstraintPoint(pick)) => {
                return self.handle_check_constraint_point(pick)
            }
            result @ CmdResult::Edit(DocumentEdit::AddDimensionalConstraint { .. }) => {
                if let Some(task) = self.handle_add_dimensional_constraint(result) {
                    return task;
                }
            }
            CmdResult::CancelWithMessage(message) => {
                return self.handle_cancel_with_message(message)
            }
            result @ CmdResult::Edit(DocumentEdit::AddRadialConstraint { .. }) => {
                if let Some(task) = self.handle_add_radial_constraint(result) {
                    return task;
                }
            }
            result @ CmdResult::Edit(DocumentEdit::AddAngularConstraint { .. }) => {
                if let Some(task) = self.handle_add_angular_constraint(result) {
                    return task;
                }
            }
            result @ CmdResult::Edit(DocumentEdit::MakeParallel { .. }) => return self.handle_make_parallel(result),
            CmdResult::Edit(DocumentEdit::AddFixedConstraint(pick)) => return self.handle_add_fixed_constraint(pick),
            CmdResult::Request(HostRequest::CheckHorizontalPoint { kind, pick }) => {
                return self.handle_check_horizontal_point(kind, pick)
            }
            result @ CmdResult::Edit(DocumentEdit::AddHorizontalConstraint { .. }) => {
                if let Some(task) = self.handle_add_horizontal_constraint(result) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::AddSymmetricConstraint {
                selection,
                axis,
                label,
            }) => {
                if let Some(task) = self.handle_add_symmetric_constraint(selection, axis, label) {
                    return task;
                }
            }
            result @ CmdResult::Edit(DocumentEdit::AddPerpendicularConstraint { .. }) => {
                if let Some(task) = self.handle_add_perpendicular_constraint(result) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::AddTangentConstraint {
                first,
                second,
                label,
            }) => {
                if let Some(task) = self.handle_add_tangent_constraint(first, second, label) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::AddConcentricConstraint {
                first,
                second,
                label,
            }) => {
                if let Some(task) = self.handle_add_concentric_constraint(first, second, label) {
                    return task;
                }
            }
            result @ CmdResult::Edit(DocumentEdit::AddCoincidentConstraint { .. }) => {
                if let Some(task) = self.handle_add_coincident_constraint(result) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::AddAutoCoincidentConstraints { handles }) => {
                self.handle_add_auto_coincident_constraints(handles);
            }
            result @ CmdResult::Edit(DocumentEdit::AddPointOnEntityConstraint { .. }) => {
                if let Some(task) = self.handle_add_point_on_entity_constraint(result) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::AddEqualDistanceConstraint { points, label }) => {
                if let Some(task) = self.handle_add_equal_distance_constraint(points, label) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::ReassociateCenterMark {
                target,
                source,
                point,
            }) => {
                if let Some(task) = self.handle_reassociate_center_mark(target, source, point) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::ReassociateCenterLine {
                target,
                first,
                second,
            }) => {
                if let Some(task) = self.handle_reassociate_center_line(target, first, second) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::FollowLine(edit)) => {
                if let Some(task) = self.handle_follow_line(edit) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::EditDimensionBreak {
                dimensions,
                operation,
            }) => {
                self.handle_edit_dimension_break(dimensions, operation);
            }
            CmdResult::Edit(DocumentEdit::EditDimensionJog { dimension, point }) => {
                self.handle_edit_dimension_jog(dimension, point);
            }
            CmdResult::Edit(DocumentEdit::ReassociateDimension {
                dimension,
                target,
                last,
            }) => {
                self.handle_reassociate_dimension(dimension, target, last);
            }
            CmdResult::Edit(DocumentEdit::SpaceDimensions {
                base,
                others,
                spacing,
            }) => {
                self.handle_space_dimensions(base, others, spacing);
            }
            CmdResult::Edit(DocumentEdit::DistributeDimensions {
                base,
                dimensions,
                offset,
            }) => {
                self.handle_distribute_dimensions(base, dimensions, offset);
            }
            CmdResult::Edit(DocumentEdit::EditAssocArray { insert, changes }) => {
                self.handle_edit_assoc_array(insert, changes);
            }
            CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, new_entities)) => {
                if let Some(task) = self.handle_replace_entity(handle, new_entities) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::CommitExplodedInsert { insert, keep_going }) => {
                let i = self.active_tab;
                if let document::EntityType::Insert(ins) = &insert {
                    let name = ins.block_name.clone();
                    self.record_block_insert(&name);
                }
                let pieces = crate::modules::draw::modify::explode::explode_entity(
                    &insert,
                    &self.tabs[i].scene.session.document,
                );
                if keep_going {
                    if let Some(task) = self.handle_commit_entities(
                        pieces,
                        preserve_commit_style,
                        preserve_commit_layer,
                    ) {
                        return task;
                    }
                } else {
                    self.handle_commit_entities_and_exit(
                        pieces,
                        preserve_commit_style,
                        preserve_commit_layer,
                    );
                }
            }
            CmdResult::Request(HostRequest::AttreqNeeded { block_name }) => {
                if let Some(task) = self.handle_attreq_needed(block_name) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::CommitLiveEntity(entity)) => {
                self.handle_commit_live_entity(entity);
            }
            CmdResult::Edit(DocumentEdit::UpdateLiveEntity {
                handle,
                entity,
                finish,
            }) => {
                self.handle_update_live_entity(handle, entity, finish);
            }
            CmdResult::Edit(DocumentEdit::FinalizeLiveEntity(handle)) => {
                self.handle_finalize_live_entity(handle);
            }
            CmdResult::Edit(DocumentEdit::RemoveLiveEntity(handle)) => {
                self.handle_remove_live_entity(handle);
            }
            CmdResult::Done => {
                self.handle_done();
            }
            CmdResult::Edit(DocumentEdit::AddCogoPoint { position, description, elevation, echo, then }) => {
                self.add_created_cogo_point(position, description, elevation, echo);
                if let Some(line) = then {
                    self.command_line.push_output(&line);
                }
                let _ = self.handle_need_point();
            }
            CmdResult::Edit(DocumentEdit::ConvertCadPoint { handle, at, description, more }) => {
                self.add_created_cogo_point(at, description, Some(at.z), false);
                self.tabs[i].scene.erase_entities(&[handle]);
                if more {
                    let _ = self.handle_need_point();
                } else {
                    use crate::command::CadCommand;
                    let next = crate::modules::civil::point_convert::selection();
                    self.command_line.push_info(&next.prompt());
                    self.tabs[i].active_cmd = Some(Box::new(next));
                }
            }
            CmdResult::Edit(DocumentEdit::AddCogoPoints { points, lines, done }) => {
                for line in &lines {
                    self.command_line.push_output(line);
                }
                for (position, description, elevation) in points {
                    self.add_created_cogo_point(position, description, elevation, false);
                }
                if done {
                    self.handle_done();
                } else {
                    let _ = self.handle_need_point();
                }
            }
            cancel @ (CmdResult::Cancel | CmdResult::CancelForSpaceChange) => {
                self.handle_cancel(cancel);
            }
            CmdResult::SelectByPath {
                path,
                closed,
                crossing,
            } => return self.handle_select_by_path(path, closed, crossing),
            CmdResult::Relaunch(cmd, handles) => {
                selection_left =
                    cmd == "_SELECT_DONE" || cmd == crate::modules::draw::select::IMPLIED_PATH_DONE;
                dispatched = self.handle_relaunch(cmd, handles);
            }
            CmdResult::Dispatch(cmd) => {
                dispatched = self.handle_dispatch(cmd);
            }
            CmdResult::Script(script) => {
                dispatched = self.handle_script(script);
            }
            CmdResult::Request(HostRequest::EditTableCell { handle, point }) => {
                if let Some(task) = self.handle_edit_table_cell(handle, point) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::MergeLayers { sources, target }) => {
                self.handle_merge_layers(sources, target);
            }
            CmdResult::Edit(DocumentEdit::MatchEntityLayer { dest, src, copy }) => {
                self.handle_match_entity_layer(dest, src, copy);
            }
            CmdResult::Edit(DocumentEdit::MatchProperties { dest, src }) => {
                if let Some(task) = self.handle_match_properties(dest, src) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::PasteClipboard { base_pt }) => {
                self.handle_paste_clipboard(base_pt);
            }
            CmdResult::Edit(DocumentEdit::PlaceLinkedTable(link)) => {
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.tabs[i].scene.clear_preview_wire();
                self.restore_pre_cmd_tangent();
                self.place_linked_table(link);
            }
            CmdResult::Edit(DocumentEdit::PlacePastedImage { image, embedded }) => {
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.tabs[i].scene.clear_preview_wire();
                self.restore_pre_cmd_tangent();
                dispatched = self.place_pasted_image(image, embedded);
            }
            CmdResult::Edit(DocumentEdit::CreateGroup { handles, name }) => {
                if let Some(task) = self.handle_create_group(handles, name) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::DeleteGroups { handles }) => {
                if let Some(task) = self.handle_delete_groups(handles) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::VpLayerOverride {
                vp_handle,
                layer,
                channel,
                value,
            }) => {
                self.handle_vp_layer_override(vp_handle, &layer, channel, &value);
            }

            CmdResult::Edit(DocumentEdit::VpLayerUpdate {
                vp_handle,
                freeze,
                thaw,
            }) => {
                self.handle_vp_layer_update(vp_handle, freeze, thaw);
            }

            CmdResult::Request(HostRequest::ZoomToWindow { p1, p2 }) => {
                self.handle_zoom_to_window(p1, p2);
            }
            CmdResult::Request(HostRequest::Show { p1, p2 }) => {
                let i = self.active_tab;
                self.tabs[i].scene.remember_current_view();
                self.tabs[i]
                    .scene
                    .zoom_to_window(p1, p2);
                // The step that asked can offer other options now, as HATCH
                // does once a gap is on screen.
                if let Some(command) = &self.tabs[i].active_cmd {
                    let options = command.options();
                    self.command_line.set_step_options(options);
                }
            }
            CmdResult::Edit(DocumentEdit::CommitAndZoom { entity, p1, p2 }) => {
                self.handle_commit_entities_and_exit(vec![entity], false, false);
                self.handle_zoom_to_window(p1, p2);
            }
            CmdResult::Edit(DocumentEdit::ScaleViewports { handles, factor }) => {
                self.handle_scale_viewports(handles, factor);
            }
            CmdResult::Request(HostRequest::TwistView(twist)) => {
                self.handle_twist_view(twist);
            }
            CmdResult::Measurement(msg) => {
                self.handle_measurement(msg);
            }
            CmdResult::ReportMeasurement(msg) => {
                self.handle_report_measurement(msg);
            }
            CmdResult::ReportError(msg) => {
                self.handle_report_error(msg);
            }
            CmdResult::ReportMessage(msg) => {
                self.command_line.push_output(&msg);
                let _ = self.handle_need_point();
            }
            CmdResult::NeedPointQuiet => {
                if let Some(task) = self.handle_need_point_quietly(true) {
                    return task;
                }
            }
            CmdResult::ReportErrorAndMeasurement(error, msg) => {
                self.command_line.push_error(&error);
                self.handle_report_measurement(msg);
            }
            CmdResult::ReportMeasurementAndDeselect(msg) => {
                self.handle_report_measurement_and_deselect(msg);
            }
            CmdResult::DeselectAndContinue => {
                self.handle_deselect_and_continue();
            }
            result @ CmdResult::Edit(DocumentEdit::AlignSelected { .. }) => {
                self.handle_align_selected(result);
            }
            CmdResult::Edit(DocumentEdit::LengthenEntity {
                handle,
                pick_pt,
                mode,
            }) => {
                if let Some(task) = self.handle_lengthen_entity(handle, pick_pt, mode) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::DivideEntity { handle, n, marker }) => {
                self.handle_divide_entity(handle, n, marker);
            }
            result @ CmdResult::Edit(DocumentEdit::MeasureEntity { .. }) => {
                self.handle_measure_entity(result);
            }
            CmdResult::Edit(DocumentEdit::PeditOp { handle, op }) => return self.handle_pedit_op(handle, op),
            CmdResult::Edit(DocumentEdit::JoinToSource { source, handles }) => {
                if let Some(task) = self.handle_join_to_source(source, handles) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::JoinEntities(handles)) => {
                if let Some(task) = self.handle_join_entities(handles) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::BreakEntity { handle, p1, p2 }) => {
                if let Some(task) = self.handle_break_entity(handle, p1, p2) {
                    return task;
                }
            }
            CmdResult::Edit(DocumentEdit::SetPlotWindow { p1, p2 }) => {
                self.handle_set_plot_window(p1, p2);
            }
            CmdResult::Request(HostRequest::QuickPrint(handles)) => return self.handle_quick_print(handles),
            CmdResult::Request(HostRequest::StretchWindow { state, action }) => {
                self.handle_stretch_window(state, action);
            }
            CmdResult::Edit(DocumentEdit::StretchEntities {
                handles,
                whole,
                areas,
                excluded_points,
                delta,
            }) => {
                if let Some(task) =
                    self.handle_stretch_entities(handles, whole, areas, excluded_points, delta)
                {
                    return task;
                }
            }
            // ── EXTRUDE ────────────────────────────────────────────────────
            result @ CmdResult::Edit(DocumentEdit::ExtrudeEntities { .. }) => {
                if let Some(task) = self.handle_extrude_entities(result) {
                    return task;
                }
            }

            // Carried out at once; the command then ends as any other does.
            CmdResult::Edit(DocumentEdit::Surfacing(request)) => {
                let _ = self.handle_surfacing(*request);
            }

            CmdResult::Edit(DocumentEdit::ThickenEntities { handles, distance }) => {
                if let Some(task) = self.handle_thicken_entities(handles, distance) {
                    return task;
                }
            }

            result @ CmdResult::Request(HostRequest::PresspullPick { .. }) => {
                self.handle_presspull_pick(result);
            }
            CmdResult::Edit(DocumentEdit::PresspullApply {
                targets,
                distance,
                color: _,
            }) => {
                self.handle_presspull_apply(targets, distance);
            }

            // ── REVOLVE ────────────────────────────────────────────────────
            result @ CmdResult::Edit(DocumentEdit::RevolveEntities { .. }) => {
                if let Some(task) = self.handle_revolve_entities(result) {
                    return task;
                }
            }
            // ── SWEEP ─────────────────────────────────────────────────────
            result @ CmdResult::Edit(DocumentEdit::SweepEntities { .. }) => {
                self.handle_sweep_entities(result);
            }

            // ── LOFT ──────────────────────────────────────────────────────
            result @ CmdResult::Edit(DocumentEdit::LoftEntities { .. }) => {
                if let Some(task) = self.handle_loft_entities(result) {
                    return task;
                }
            }

            result @ CmdResult::Edit(DocumentEdit::SolidEdgeBlend { .. }) => {
                return self.handle_solid_edge_blend(result)
            }

            CmdResult::Edit(DocumentEdit::SolidShell {
                handle,
                actions,
                distance,
            }) => return self.handle_solid_shell(handle, actions, distance),

            CmdResult::Edit(DocumentEdit::SolidEdit(request)) => return self.handle_solid_edit(*request),

            CmdResult::Edit(DocumentEdit::ExtractEdges(handles)) => return self.handle_extract_edges(handles),

            CmdResult::Edit(DocumentEdit::SolidSubtract {
                bases,
                cutters,
                convert_meshes,
            }) => return self.handle_solid_subtract(bases, cutters, convert_meshes),

            CmdResult::Edit(DocumentEdit::SliceEntities {
                targets,
                plane,
                keep_point,
            }) => return self.handle_slice_entities(targets, plane, keep_point),

            CmdResult::Edit(DocumentEdit::SliceSurfaceEntities {
                targets,
                cutter,
                keep_point,
            }) => return self.handle_slice_surface_entities(targets, cutter, keep_point),

            result @ CmdResult::Edit(DocumentEdit::HatcheditApply { .. }) => {
                if let Some(task) = self.handle_hatchedit_apply(result) {
                    return task;
                }
            }
            result @ CmdResult::Request(HostRequest::OpenMTextEditor { .. }) => {
                self.handle_open_mtext_editor(result);
            }
            CmdResult::Request(HostRequest::SuspendForMTextInput {
                pos,
                initial,
                height,
            }) => {
                self.handle_suspend_for_mtext_input(pos, initial, height);
            }
            CmdResult::Request(HostRequest::SuspendForDimensionText { pos, initial }) => {
                let height = self.tabs[self.active_tab]
                    .scene
                    .creation_dimension_text_height();
                self.handle_suspend_for_mtext_input(pos, initial, height);
            }
            result @ CmdResult::Request(HostRequest::OpenTextEditor { .. }) => {
                self.handle_open_text_editor(result);
            }
            CmdResult::Request(HostRequest::SuspendForTextInput { pos, entity }) => {
                self.handle_suspend_for_text_input(pos, entity);
            }
            CmdResult::Request(HostRequest::EditTextEntity { handle }) => return self.handle_edit_text_entity(handle),
            CmdResult::Request(HostRequest::SuspendForTextEdit { handle }) => {
                return self.handle_suspend_for_text_edit(handle)
            }
            CmdResult::UndoDocument => {
                self.handle_undo_document();
            }
            CmdResult::Request(HostRequest::SetTexteditMode(val)) => {
                self.handle_set_textedit_mode(val);
            }
            CmdResult::Edit(DocumentEdit::EditDimensions { handles, operation }) => {
                self.handle_edit_dimensions(handles, operation);
            }
            CmdResult::Edit(DocumentEdit::DdeditEntity { handle, new_text }) => {
                if let Some(task) = self.handle_ddedit_entity(handle, new_text) {
                    return task;
                }
            }
            CmdResult::ReturnPoint(_) => {
                self.handle_return_point();
            }
        }
        // When no command is running the ribbon tool button still has to
        // visually deactivate. Keyboard focus is assigned below to whichever
        // editor currently owns typed input. Re-read the active tab: a
        // dispatched command (CLOSE, an SDI open) may have closed tab `i`.
        if self.tabs[self.active_tab].active_cmd.is_none() {
            self.ribbon.deactivate_tool();
        }
        // The rich text canvas owns keyboard editing itself. Leaving the
        // hidden command input focused would make it consume Left/Right before
        // the editor can handle them.
        // A selection left for the next shortcut is in the same case: a
        // focused command field would take Ctrl+C for itself, as it does
        // after SELECTALL.
        let focus = if self.mtext_editor.is_some() || selection_left {
            self.unfocus_widgets()
        } else if self.text_inline.is_some() {
            // The in-place TEXT editor needs keyboard focus on its own field.
            iced::widget::operation::focus(iced::widget::Id::new(super::view::TEXT_INLINE_ID))
        } else {
            self.focus_cmd_input()
        };
        crate::ui::ribbon::keytip_note_command_finished();
        // MULTIPLE: the command ended without Escape, so it starts again.
        let tab = &self.tabs[self.active_tab];
        let again = match (&tab.active_cmd, &tab.multiple_cmd) {
            (None, Some(cmd)) => Task::done(Message::Command(cmd.clone())),
            _ => Task::none(),
        };
        Task::batch([dispatched, focus, again])
    }

    // --- C2a handlers: flow / lifecycle (thin-router targets, bodies moved verbatim) ---

    fn handle_need_point(&mut self) -> Option<Task<Message>> {
        self.handle_need_point_quietly(false)
    }

    /// [`Self::handle_need_point`], leaving the prompt unprinted when `quiet`.
    fn handle_need_point_quietly(&mut self, quiet: bool) -> Option<Task<Message>> {
        if let Some(task) = self.answer_point_field(quiet) {
            return Some(task);
        }
        let i = self.active_tab;
        // ATTEDIT finished its entity pick: hand the chosen block off to
        // the attribute editor dialog and end the command (open_attribute
        // _editor reports "no attributes" / "select a block" as needed).
        let attedit_handle = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|c| c.attribute_edit().and_then(|c| c.attedit_pending_handle()));
        if let Some(ins_handle) = attedit_handle {
            let mode = self.tabs[i]
                .active_cmd
                .as_ref()
                .and_then(|c| c.attribute_edit().and_then(|c| c.attedit_mode()));
            if let Some((kind, current)) = mode {
                // Back to the window's block (Enter / Esc at Select block),
                // or a pick the prompt refuses: say why and ask again.
                let back = current == Some(ins_handle);
                let refusal = (!back)
                    .then(|| self.attedit_refusal(i, ins_handle, kind, current.is_some()))
                    .flatten();
                if let Some(msg) = refusal {
                    if !msg.is_empty() {
                        self.command_line.push_output(crate::t!(msg).as_ref());
                    }
                    self.start_attedit_pick(kind, current);
                    return Some(Task::none());
                }
                self.tabs[i].active_cmd = None;
                self.command_line.set_step_options(Vec::new());
                match kind {
                    crate::modules::draw::modify::attedit::AtteditKind::Enhanced => {
                        self.open_attribute_editor(ins_handle)
                    }
                    crate::modules::draw::modify::attedit::AtteditKind::Classic => {
                        self.open_attribute_value_form(ins_handle)
                    }
                }
                return Some(Task::none());
            }
            self.tabs[i].active_cmd = None;
            self.command_line.set_step_options(Vec::new());
            self.open_attribute_editor(ins_handle);
            return Some(Task::none());
        }
        let heading = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|c| c.prompt_heading());
        if let Some(h) = heading.filter(|_| !quiet) {
            self.command_line.push_info(&h);
        }
        let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        if let Some(p) = prompt.filter(|p| !quiet && !p.is_empty()) {
            self.command_line.push_info(&p);
        }
        let opts = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.options())
            .unwrap_or_default();
        self.command_line.set_step_options(opts);
        if !self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.entity_pick_options().is_some_and(|c| c.entity_pick_highlights_hover()))
        {
            self.tabs[i].scene.set_hover_highlight(None);
        }
        // The command may have advanced to a step with a different
        // dynamic-input shape (e.g. FILLET object-pick → radius entry).
        // Rebuild the fields now so the matching box appears immediately
        // and typed digits land in it rather than the command line,
        // instead of waiting for the next cursor move to resync.
        self.sync_dyn_fields();
        self.refresh_area_preview(i);
        None
    }

    fn handle_preview(&mut self, wire: crate::scene::model::wire_model::WireModel) {
        let i = self.active_tab;
        self.tabs[i].scene.set_preview_wires(vec![wire]);
        let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        if let Some(p) = prompt {
            self.command_line.push_info(&p);
        }
    }

    fn handle_interim_wire(&mut self, wire: crate::scene::model::wire_model::WireModel) {
        let i = self.active_tab;
        self.tabs[i].scene.set_interim_wire(wire);
        let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        if let Some(p) = prompt {
            self.command_line.push_info(&p);
        }
    }

    fn handle_done(&mut self) {
        crate::ui::ribbon::keytip_note_command_finished();
        let i = self.active_tab;
        self.tabs[i].scene.clear_preview_wire();
        if self.tabs[i].suspended_cmd.is_some() {
            self.tabs[i].active_cmd = self.tabs[i].suspended_cmd.take();
            let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
            if let Some(p) = prompt {
                self.command_line.push_info(&p);
            }
            let opts = self.tabs[i]
                .active_cmd
                .as_ref()
                .map(|c| c.options())
                .unwrap_or_default();
            self.command_line.set_step_options(opts);
            self.refresh_active_cmd_preview(i);
        } else {
            self.tabs[i].suspended_cmd = None;
            self.tabs[i].active_cmd = None;
            self.tabs[i].snap_result = None;
            self.restore_pre_cmd_tangent();
            // The command ended: a plugin undo group the tab still holds is
            // closed as its own end would close it (the step lands when the
            // gesture changed something, an unchanged group is discarded) —
            // but not when a plugin request is driving this command
            // (`plugin_request_active`): that request's batch opened the
            // group and ends it itself across its own commands, so one
            // command's end inside it must not close it. The web build has
            // no plugin host to hold a group.
            #[cfg(not(target_arch = "wasm32"))]
            if !self.plugins.plugin_request_active {
                crate::app::plugin_host::HostSession::new(self, i).op_close_tab_group();
            }
        }
    }

    /// A box or pair Parameter Set is one operation: when its action steps are
    /// abandoned, the parameter it placed is taken back with them so a rerun
    /// does not author a second copy.
    pub(super) fn rollback_cancelled_parameter_set(&mut self) {
        let i = self.active_tab;
        let Some(snapshot) = self.tabs[i].pending_set_snapshot.take() else {
            return;
        };
        let (document, dirty) = *snapshot;
        self.tabs[i]
            .scene
            .session.document
            .record_all_entities_for_transaction();
        self.tabs[i].scene.session.document = document;
        self.tabs[i].dirty = dirty;
        self.tabs[i].selected_authoring = None;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
    }

    fn handle_cancel(&mut self, cancel: CmdResult) {
        crate::ui::ribbon::keytip_note_command_finished();
        let i = self.active_tab;
        self.tabs[i].multiple_cmd = None;
        if self.tabs[i].pending_parameter_set_follow_up.is_some()
            || self.tabs[i].pending_xy_box_set.is_some()
            || self.tabs[i].pending_action_pair.is_some()
        {
            self.rollback_cancelled_parameter_set();
        }
        self.tabs[i].pending_parameter_set_follow_up = None;
        self.tabs[i].pending_xy_box_set = None;
        self.tabs[i].pending_action_pair = None;
        self.tabs[i].measurement.clear();
        let space_changed = matches!(cancel, CmdResult::CancelForSpaceChange);
        self.tabs[i].scene.clear_preview_wire();
        if !space_changed && self.tabs[i].suspended_cmd.is_some() {
            if let Some(point) = self.tabs[i]
                .active_cmd
                .as_ref()
                .and_then(|c| c.point_step_details().and_then(|cap| cap.modifier_restore_point()))
            {
                self.point_input.last_point = point;
                self.reset_tracking_after_point();
            }
            self.tabs[i].active_cmd = self.tabs[i].suspended_cmd.take();
            self.sync_dyn_fields();
            let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
            if let Some(p) = prompt {
                self.command_line.push_info(&p);
            }
            let opts = self.tabs[i]
                .active_cmd
                .as_ref()
                .map(|c| c.options())
                .unwrap_or_default();
            self.command_line.set_step_options(opts);
            self.refresh_active_cmd_preview(i);
        } else {
            self.tabs[i].suspended_cmd = None;
            self.tabs[i].active_cmd = None;
            self.tabs[i].snap_result = None;
            self.restore_pre_cmd_tangent();
            self.command_line.push_info(
                crate::t!(if space_changed {
                    "Command cancelled because the active drawing space changed."
                } else {
                    "Command cancelled."
                })
                .as_ref(),
            );
            // The cancelled command's gesture is over: a plugin undo group
            // the tab still holds is closed as its own end would close it,
            // so a later write is not refused for an open group — unless a
            // plugin request is driving this command (`plugin_request_active`):
            // that request's batch opened the group and ends it itself, so a
            // command of its own it cancels must not close it. The web
            // build has no plugin host to hold a group.
            #[cfg(not(target_arch = "wasm32"))]
            if !self.plugins.plugin_request_active {
                crate::app::plugin_host::HostSession::new(self, i).op_close_tab_group();
            }
        }
    }

    fn handle_cancel_with_message(&mut self, message: String) -> Task<Message> {
        for line in message.lines() {
            self.command_line.push_error(line);
        }
        self.apply_cmd_result(CmdResult::Cancel)
    }

    /// Whether a world point lies inside the drawing area as it is shown.
    /// Without a sized canvas (no window yet) every point counts as shown.
    pub(super) fn typed_point_in_view(&self, i: usize, wcs: glam::DVec3) -> bool {
        let canvas = self.tabs[i].scene.selection.borrow().view.vp_size;
        if canvas.0 <= 0.0 || canvas.1 <= 0.0 {
            return true;
        }
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: canvas.0,
            height: canvas.1,
        };
        let edit_cam = self.tabs[i]
            .scene
            .viewport_edit_frame(canvas)
            .map(|(cam, _)| cam);
        let (view_rot, eye, _) = self.pick_view(i, &edit_cam, bounds);
        crate::scene::view::projection::project_screen(view_rot, eye, bounds, wcs).is_some_and(
            |p| (0.0..=bounds.width).contains(&p.x) && (0.0..=bounds.height).contains(&p.y),
        )
    }

    /// The canvas a typed window or path is tested on. A drawing no window
    /// shows (`--serve`, or a tab not drawn yet) has none: projected onto an
    /// empty canvas every point falls together, so it gets one of a usual size.
    fn pick_canvas(&self, i: usize) -> (f32, f32) {
        let canvas = self.tabs[i].scene.selection.borrow().view.vp_size;
        if canvas.0 > 0.0 && canvas.1 > 0.0 {
            canvas
        } else {
            (1600.0, 900.0)
        }
    }

    /// A window between two typed corners, run through the same box test
    /// as a dragged one: a box upright on the screen (so in a twisted or 3D
    /// view its sides follow the screen), window or crossing by the drag's
    /// rule, and the same filters.
    pub(super) fn select_typed_window(
        &mut self,
        first: glam::DVec3,
        second: glam::DVec3,
    ) -> Task<Message> {
        let i = self.active_tab;
        let canvas = self.pick_canvas(i);
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: canvas.0,
            height: canvas.1,
        };
        let edit_cam = self.tabs[i]
            .scene
            .viewport_edit_frame(canvas)
            .map(|(cam, _)| cam);
        let (view_rot, eye, _) = self.pick_view(i, &edit_cam, bounds);
        let a = crate::scene::pick::hit_test::world_to_screen(first, view_rot, eye, bounds);
        let p = crate::scene::pick::hit_test::world_to_screen(second, view_rot, eye, bounds);
        let crossing = {
            // A Window / Crossing keyword holds for this one box, as for a
            // dragged one.
            let mut selection = self.tabs[i].scene.selection.borrow_mut();
            let gesture = &mut selection.gesture;
            let crossing = if gesture.box_crossing_locked {
                gesture.box_crossing
            } else {
                crate::scene::selection_box_crossing(a, p)
            };
            gesture.box_crossing = false;
            gesture.box_crossing_locked = false;
            crossing
        };
        let (mut handles, _) = self.box_selection_handles(i, &edit_cam, bounds, a, p, crossing);
        handles.retain(|&h| self.tabs[i].scene.passes_selection_filter(h));
        self.filter_handles_reject_locked(i, &mut handles);
        self.point_input.last_pick = Some((handles.clone(), self.selection_ui.select_remove_mode));
        if self.selection_ui.select_remove_mode {
            self.tabs[i].scene.deselect_entities(&handles);
        } else {
            self.tabs[i].scene.select_entities(&handles);
            self.tabs[i].scene.expand_selection_for_groups(&handles);
        }
        self.refresh_properties();
        let selected: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.feed_command(StepInput::SelectionComplete(selected))
    }

    /// What a Fence / WPolygon / CPolygon catches. The hit test lives here,
    /// where the camera and the drawing's geometry are; everything after it
    /// matches what a lasso does, Remove included.
    fn path_pick_handles(
        &mut self,
        i: usize,
        path: &[[f64; 2]],
        closed: bool,
        crossing: bool,
    ) -> Vec<Handle> {
        let pts_3d: Vec<glam::DVec3> = path
            .iter()
            .map(|p| glam::DVec3::new(p[0], p[1], 0.0))
            .collect();
        self.path_pick_handles_3d(i, &pts_3d, closed, crossing)
    }

    /// 3D world-space counterpart of [`Self::path_pick_handles`], preserving
    /// Z coordinates when picking in an active UCS or 3D plane.
    pub(super) fn path_pick_handles_3d(
        &mut self,
        i: usize,
        path: &[glam::DVec3],
        closed: bool,
        crossing: bool,
    ) -> Vec<Handle> {
        let canvas = self.pick_canvas(i);
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: canvas.0,
            height: canvas.1,
        };
        let edit_cam = self.tabs[i]
            .scene
            .viewport_edit_frame(canvas)
            .map(|(cam, _)| cam);
        let (view_rot, eye, all_wires) = self.pick_view(i, &edit_cam, bounds);
        let screen: Vec<iced::Point> = path
            .iter()
            .map(|&p| crate::scene::pick::hit_test::world_to_screen(p, view_rot, eye, bounds))
            .collect();
        let all_wires = if screen.iter().all(|point| bounds.contains(*point)) {
            all_wires
        } else {
            self.tabs[i].scene.whole_hit_test_wires()
        };
        self.tabs[i].scene.path_hit_handles(
            &screen,
            crossing,
            !closed,
            all_wires,
            view_rot,
            eye,
            bounds,
            |point| self.cursor_model_point(i, &edit_cam, point, bounds),
        )
    }

    /// SELECTIONPREVIEW while a path is picked: highlight what it would
    /// catch with the cursor as its next vertex, as a box does while drawn.
    pub(in crate::app) fn refresh_path_selection_preview(&mut self, i: usize, cursor: glam::DVec3) {
        let Some(path) = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.selection_options().and_then(|c| c.selection_path()))
        else {
            return;
        };
        let bit = if path.implied { 1 } else { 2 };
        let navigating =
            self.tabs[i].orbit_mode || self.tabs[i].pan_mode || self.tabs[i].zoom_dynamic_mode;
        let mut points_3d = if !path.points_3d.is_empty() {
            path.points_3d
        } else {
            path.points
                .iter()
                .map(|p| glam::DVec3::new(p[0], p[1], 0.0))
                .collect()
        };
        points_3d.push(cursor);
        let enough = if path.closed { 3 } else { 2 };
        if self.theme.model_space.selection_preview & bit == 0 || navigating || points_3d.len() < enough
        {
            self.tabs[i].scene.set_box_hover_highlights(&[]);
            return;
        }
        if path.closed {
            points_3d.push(points_3d[0]);
        }
        let mut handles =
            self.path_pick_handles_3d(i, &points_3d, path.closed, path.crossing);
        handles.retain(|&h| self.tabs[i].scene.passes_selection_filter(h));
        self.filter_handles_reject_locked(i, &mut handles);
        self.tabs[i].scene.set_box_hover_highlights_limited(
            &handles,
            self.theme.model_space.selection_preview_limit as usize,
        );
    }

    fn handle_select_by_path(
        &mut self,
        path: Vec<[f64; 2]>,
        closed: bool,
        crossing: bool,
    ) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].scene.set_box_hover_highlights(&[]);
        let handles = self.path_pick_handles(i, &path, closed, crossing);
        self.point_input.last_pick = Some((handles.clone(), self.selection_ui.select_remove_mode));
        if self.selection_ui.select_remove_mode {
            for h in &handles {
                self.tabs[i].scene.deselect_entity(*h);
            }
        } else {
            for h in &handles {
                self.tabs[i].scene.select_entity(*h, false);
            }
            self.tabs[i].scene.expand_selection_for_groups(&handles);
        }
        self.refresh_properties();
        let selected: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.feed_command(StepInput::SelectionComplete(selected))
    }

    #[inline(never)]
    fn handle_pdf_password(
        &mut self,
        path: String,
        input: String,
        stage: crate::scene::model::pdf_password::Stage,
        remembered: bool,
        attach: bool,
    ) -> Task<Message> {
        use crate::ui::window::pdf_password_dialog::PdfPasswordThen;
        let then = PdfPasswordThen::Command { input, attach };
        self.open_pdf_password(&path, stage, remembered, then)
    }

    fn handle_relaunch(&mut self, cmd: String, handles: Vec<Handle>) -> Task<Message> {
        let i = self.active_tab;
        // Objects gathered by part (SUbobject) keep their picked parts into
        // the command the selection is handed to.
        let segments = std::mem::take(&mut self.tabs[i].scene.session.selection_set.sub_segments);
        let parts = std::mem::take(&mut self.tabs[i].scene.session.selection_set.sub_parts);
        self.tabs[i].scene.session.deselect_all();
        for h in &handles {
            self.tabs[i].scene.select_entity(*h, false);
        }
        self.tabs[i].scene.session.selection_set.sub_segments = segments
            .into_iter()
            .filter(|(handle, _)| handles.contains(handle))
            .collect();
        self.tabs[i].scene.session.selection_set.sub_parts = parts
            .into_iter()
            .filter(|(handle, _)| handles.contains(handle))
            .collect();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        self.dispatch_command(&cmd)
    }

    fn handle_dispatch(&mut self, cmd: String) -> Task<Message> {
        let i = self.active_tab;
        // The feature line commands' lists and offsets: the command goes on.
        if let Some(task) = self.feature_line_dispatch(&cmd) {
            return task;
        }
        // End this interactive front-end, then run the assembled command
        // through the normal dispatcher. Selection is left untouched.
        // The option picked in DIMCONSTRAINT becomes its next default;
        // the same command run on its own leaves the default alone.
        // DIM's Offset sets the drawing's DIMDLI; the series goes on.
        if let Some(value) = cmd
            .strip_prefix("_DIM_SET_DIMDLI ")
            .and_then(|value| value.trim().parse::<f64>().ok())
        {
            self.tabs[i].scene.session.document.header.dim_line_increment = value;
            self.tabs[i].dirty = true;
            if let Some(command) = self.tabs[i].active_cmd.as_ref() {
                let (prompt, options) = (command.prompt(), command.options());
                self.command_line.push_info(&prompt);
                self.command_line.set_step_options(options);
            }
            return Task::none();
        }
        // DIM's answer about the dimensions it placed one over; DIM (or its
        // continued series) goes on.
        if let Some(rest) = cmd.strip_prefix("_DIM_OVERLAP ") {
            let mut parts = rest.split_whitespace();
            let choice = parts.next().and_then(|v| v.chars().next()).unwrap_or('N');
            let new = parts
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .map(document::Handle::new);
            let others: Vec<document::Handle> = parts
                .next()
                .unwrap_or("")
                .split(',')
                .filter_map(|v| v.parse::<u64>().ok())
                .map(document::Handle::new)
                .collect();
            if let (Some(new), false) = (new, others.is_empty() || choice == 'N') {
                let dimdli =
                    crate::scene::creation_style::drawing_dimdli(&self.tabs[i].scene.session.document);
                self.push_undo_snapshot(i, "DIM");
                dim_edit::apply_dim_overlap(&mut self.tabs[i].scene, choice, new, &others, dimdli);
                self.tabs[i].dirty = true;
            }
            if let Some(command) = self.tabs[i].active_cmd.as_ref() {
                let (prompt, options) = (command.prompt(), command.options());
                self.command_line.push_info(&prompt);
                self.command_line.set_step_options(options);
            }
            return Task::none();
        }
        let from_menu = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.name() == "DIMCONSTRAINT");
        if from_menu {
            match cmd.as_str() {
                "DCRADIUS" => self.constraint_ui.dim_constraint_last = "Radius",
                "DCDIAMETER" => self.constraint_ui.dim_constraint_last = "Diameter",
                "DCCONVERT" => self.constraint_ui.dim_constraint_last = "Convert",
                _ => {}
            }
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        // The command handing off is already in the Repeat menu and ↑/↓
        // recall; the internal line it hands to (`BLOCK_POINT_PICKED x y z`)
        // must not land there too (#2170).
        self.dispatch_unrecorded(&cmd)
    }

    pub(in crate::app) fn is_lisp_flush_line(line: &str) -> bool {
        let line = line.trim();
        if line.eq_ignore_ascii_case("LSPFLUSH") {
            return true;
        }
        if let Some((verb, ticket)) = line.split_once(char::is_whitespace) {
            return verb.eq_ignore_ascii_case("LSPFLUSH") && ticket.trim().parse::<u64>().is_ok();
        }
        false
    }

    pub(in crate::app) fn is_valid_py_resume_script(script: &str) -> bool {
        let mut lines = script.lines().map(str::trim).filter(|line| !line.is_empty());
        let Some(line) = lines.next() else {
            return false;
        };
        if lines.next().is_some() {
            return false;
        }
        // Internal LISP flush/resume callbacks from an ending interactive routine.
        if Self::is_lisp_flush_line(line) {
            return true;
        }
        // A LISP routine driven on after a command it ran (#5215).
        if let Some(ticket) = line.strip_prefix("LSPRESUME ") {
            return ticket.trim().parse::<u64>().is_ok();
        }
        let Some(rest) = line.strip_prefix("PY_RESUME ") else {
            return false;
        };
        let Some((token, path)) = rest.trim().split_once(char::is_whitespace) else {
            return false;
        };
        token.parse::<u64>().is_ok() && !path.trim().is_empty()
    }

    pub(in crate::app) fn handle_script(&mut self, script: String) -> Task<Message> {
        let i = self.active_tab;
        // A plugin command's script starts from an empty selection.
        let from_plugin = self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|c| c.name() == "PLUGIN");
        if from_plugin {
            self.tabs[i].scene.session.deselect_all();
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();

        let mut lines: std::collections::VecDeque<String> = script
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();

        // Dispatch internal `LSPFLUSH` / `LSPFLUSH <ticket>` callbacks from a plugin
        // synchronously right here: they only commit deferred edits or flush buffered
        // output, so they must not be gated by `SCRIPTCOMMANDS`, wait for a frame,
        // display "LSPFLUSH is running …", or pollute recent-command history.
        if from_plugin {
            let pass = std::mem::replace(&mut self.plugins.plugin_frame_pass, true);
            while lines.front().is_some_and(|l| Self::is_lisp_flush_line(l)) {
                let flush_line = lines.pop_front().unwrap();
                let _ = crate::plugin::try_dispatch(self, self.active_tab, &flush_line);
            }
            self.plugins.plugin_frame_pass = pass;
            if lines.is_empty() {
                return Task::none();
            }
        }

        let remaining_script = lines.iter().cloned().collect::<Vec<_>>().join("\n");
        let restricted = from_plugin && !Self::is_valid_py_resume_script(&remaining_script);
        if restricted {
            if !self.prefs.script_commands {
                self.command_line.push_error(
                    "running commands from a script is turned off (SCRIPTCOMMANDS = 0); turn it on at the command line with SCRIPTCOMMANDS 1",
                );
                return Task::none();
            }
            for line in &lines {
                if let Err(err) = self.check_script_command_allowed(line) {
                    self.command_line.push_error(&err);
                    return Task::none();
                }
            }
        }
        // Each line answers the prompts the previous one left open; a line
        // that starts a plugin command first lets the window draw (#3650).
        self.run_script_lines(lines, restricted)
    }

    fn handle_measurement(&mut self, msg: String) {
        self.remember_measurement(&msg);
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        if !msg.is_empty() {
            self.command_line.push_output(&msg);
        }
    }

    fn handle_report_measurement(&mut self, msg: String) {
        self.remember_measurement(&msg);
        let i = self.active_tab;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.refresh_area_preview(i);
        self.command_line.push_output(&msg);
        // Reports can advance a step (LAYMRG's warning or Name input), so
        // refresh its options and dynamic input along with the prompt.
        let _ = self.handle_need_point();
    }

    fn handle_report_error(&mut self, msg: String) {
        let i = self.active_tab;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.command_line.push_rejection(&msg);
        // Reports can advance a step (LAYMRG's warning or Name input), so
        // refresh its options and dynamic input along with the prompt.
        let _ = self.handle_need_point();
    }

    fn handle_report_measurement_and_deselect(&mut self, msg: String) {
        self.remember_measurement(&msg);
        let i = self.active_tab;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].scene.clear_preview_wire();
        self.refresh_area_preview(i);
        self.refresh_properties();
        self.command_line.push_output(&msg);
        if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
            self.command_line.push_info(&prompt);
        }
    }

    fn handle_deselect_and_continue(&mut self) {
        let i = self.active_tab;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].scene.clear_preview_wire();
        self.refresh_area_preview(i);
        self.refresh_properties();
        if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
            self.command_line.push_info(&prompt);
        }
    }

    fn handle_undo_document(&mut self) {
        let i = self.active_tab;
        let active = self.tabs[i].active_cmd.take();
        // The command's own Undo option takes back its last change only,
        // never the whole step of an earlier command.
        self.undo_entries_reported(1, true);
        self.tabs[i].active_cmd = active;
        if self.tabs[i]
            .active_cmd
            .as_ref()
            .is_some_and(|command| command.name() == "PEDIT")
        {
            let entities: Vec<_> = self.tabs[i].scene.session.document.entities().cloned().collect();
            if let Some(command) = self.tabs[i].active_cmd.as_mut() {
                for entity in entities {
                    if let Some(c) = command.pick_injection_mut() { c.inject_picked_entity(entity) }
                }
            }
        }
        {
            let tab = &mut self.tabs[i];
            if let Some(command) = tab.active_cmd.as_mut() {
                if let Some(c) = command.document_feedback_mut() { c.on_document_undone(&tab.scene.session.document) }
            }
        }
        let prompt = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt());
        if let Some(p) = prompt {
            self.command_line.push_info(&p);
        }
    }

    fn handle_return_point(&mut self) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
    }
    // --- C2a handlers: group / table (thin-router targets, bodies moved verbatim) ---

    fn handle_create_group(
        &mut self,
        mut handles: Vec<Handle>,
        name: String,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        handles.retain(|handle| !self.tabs[i].scene.is_layer_locked(*handle));
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        if handles.is_empty() {
            return Some(Task::none());
        }
        let undo = self.begin_group_undo(i, "GROUP");
        self.tabs[i].scene.create_group(name.clone(), handles);
        self.tabs[i].dirty = true;
        self.commit_group_undo(i, undo);
        self.command_line
            .push_info(crate::tf!("Group \"{}\" created.", name).as_ref());
        None
    }

    fn handle_delete_groups(&mut self, mut handles: Vec<Handle>) -> Option<Task<Message>> {
        let i = self.active_tab;
        handles.retain(|handle| !self.tabs[i].scene.is_layer_locked(*handle));
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        if handles.is_empty() {
            return Some(Task::none());
        }
        let undo = self.begin_group_undo(i, "UNGROUP");
        let count = self.tabs[i].scene.delete_groups_containing(&handles);
        self.tabs[i].dirty = true;
        self.commit_group_undo(i, undo);
        // Grips picked before UNGROUP still show the dissolved group's box.
        self.refresh_selected_grips();
        if count > 0 {
            self.command_line
                .push_info(crate::tf!("{} group(s) dissolved.", count).as_ref());
        } else {
            self.command_line
                .push_info(crate::t!("No groups found for selected objects.").as_ref());
        }
        None
    }

    fn handle_edit_table_cell(
        &mut self,
        handle: Handle,
        point: glam::DVec3,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        // TABLEDIT's pick: end the pick phase and hand (table, point)
        // to the shared cell-edit launcher. A miss or a locked cell
        // re-prompts until a valid table cell is selected.
        use crate::modules::annotate::table_cmd::{table_cell_at, TableCellEditStart};
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();

        if handle == document::Handle::NULL && self.selection_ui.selection_cycling == 2 {
            let mut candidates = Vec::new();
            for entity in self.tabs[i].scene.session.document.entities() {
                if let document::EntityType::Table(table) = entity {
                    let h = table.common.handle;
                    let style = table.table_style_handle.and_then(|style_handle| {
                        self.tabs[i]
                            .scene
                            .session.document
                            .objects
                            .get(&style_handle)
                            .and_then(|object| match object {
                                document::objects::ObjectType::TableStyle(style) => Some(&**style),
                                _ => None,
                            })
                    });
                    if table_cell_at(table, style, point).is_some() {
                        candidates.push(h);
                    }
                }
            }
            if candidates.len() >= 2 {
                self.selection_ui.cycle_candidates = Some(crate::app::SelectionCycle {
                    tab_id: self.tabs[i].id,
                    point: self.quick_properties_anchor,
                    handles: candidates,
                    modifiers: None,
                    entity_pick: None,
                    before: None,
                    live: None,
                });
                return Some(Task::none());
            }
        }

        let result = self.begin_table_cell_edit(i, handle, point);
        let command_line = std::mem::take(&mut self.table_edit_ui.table_edit_command_line);
        match result {
            TableCellEditStart::Started => {}
            TableCellEditStart::LockedCell => {
                self.command_line
                    .push_error(crate::t!("The cell is content locked.").as_ref());
                let _ = self.dispatch_command(if command_line {
                    "-TABLEDIT"
                } else {
                    "TABLEDIT"
                });
            }
            TableCellEditStart::NoCell => {
                self.command_line
                    .push_error(crate::t!("No editable table cell picked.").as_ref());
                let _ = self.dispatch_command(if command_line {
                    "-TABLEDIT"
                } else {
                    "TABLEDIT"
                });
            }
        }
        None
    }
    // --- C2a handlers: mleader (thin-router targets, bodies moved verbatim) ---

    fn handle_set_quick_dimension_snap_priority(&mut self, priority: u8) {
        let i = self.active_tab;
        self.prefs.quick_dimension_snap_priority = priority.min(1);
        self.persist_settings_if_changed();
        let prompt = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|command| command.prompt());
        if let Some(prompt) = prompt {
            self.command_line.push_info(&prompt);
        }
    }

    fn handle_align_mleaders(
        &mut self,
        mut handles: Vec<Handle>,
        reference: Option<Handle>,
        mode: crate::modules::annotate::mleader_edit::MLeaderAlignMode,
        spacing: f64,
        from: glam::DVec3,
        to: glam::DVec3,
    ) {
        let i = self.active_tab;
        handles.retain(|handle| {
            !self.tabs[i].scene.is_layer_locked(*handle)
                && matches!(
                    self.tabs[i].scene.session.document.get_entity(*handle),
                    Some(document::EntityType::MultiLeader(_))
                )
        });
        if !handles.is_empty() {
            self.push_undo_snapshot(i, "MLEADERALIGN");
            let request = MLeaderAlign {
                reference,
                mode,
                spacing,
                from,
                to,
            };
            if apply_mleader_align(&mut self.tabs[i].scene, &handles, &request) {
                self.tabs[i].dirty = true;
            }
        }
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
    }

    fn handle_collect_mleaders(
        &mut self,
        handles: Vec<Handle>,
        point: glam::DVec3,
        layout: crate::modules::annotate::mleader_edit::MLeaderCollectLayout,
    ) {
        let i = self.active_tab;
        let collected: Vec<Handle> = handles
            .into_iter()
            .filter(|handle| {
                !self.tabs[i].scene.is_layer_locked(*handle)
                    && matches!(
                        self.tabs[i].scene.session.document.get_entity(*handle),
                        Some(document::EntityType::MultiLeader(leader))
                            if leader.content_type == document::entities::LeaderContentType::Block
                    )
            })
            .collect();
        if !collected.is_empty() {
            self.push_undo_snapshot(i, "MLEADERCOLLECT");
            if apply_mleader_collect(&mut self.tabs[i].scene, &collected, point, layout) {
                self.tabs[i].dirty = true;
            }
        }
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
    }
    // --- C2a handlers: property_match (thin-router targets, bodies moved verbatim) ---

    // --- C2a handlers: viewport (thin-router targets, bodies moved verbatim) ---

    // --- C2a handlers: text_edit (thin-router targets, bodies moved verbatim) ---

    // --- C2b handlers: entity_commit (thin-router targets, bodies moved verbatim) ---

    // --- C2b handlers: clipboard (thin-router targets, bodies moved verbatim) ---

    /// Restore the tangent-snap / ortho state that was in effect before the command started.
    /// Recreate clipboard-dependency records (layer / linetype / text + dim
    /// style) in tab `i`'s document for any the copied entities reference but
    /// this drawing doesn't already have. Each recreated record gets a fresh
    /// handle from the target document so it can't collide with an existing
    /// one. No-op for same-document pastes (the records already exist). (#129)
    pub(super) fn merge_dependencies(&mut self, i: usize, deps: &crate::app::ClipboardDeps) {
        if deps.is_empty() {
            return;
        }
        // Single shared copy — see `clipboard::merge_table_records`.
        clipboard::merge_table_records(&mut self.tabs[i].scene.session.document, deps);
    }

    // --- C2d handlers: constraint (thin-router targets, bodies moved verbatim) ---

    // --- C2d handlers: dim_edit (thin-router targets, bodies moved verbatim) ---

    pub(super) fn restore_pre_cmd_tangent(&mut self) {
        if let Some(was_on) = self.point_input.pre_cmd_tangent.take() {
            if !was_on {
                self.snapper.enabled.remove(&crate::snap::SnapType::Tangent);
            }
        }
        if self.drafting_settings.rect_suppressed_ortho {
            self.drafting_settings.rect_suppressed_ortho = false;
            self.drafting_settings.ortho_mode = true;
            self.prefs.polar = false;
        }
    }
}

/// Clone one captured xdictionary subtree into `doc` with fresh handles,
/// remapping every internal reference (and the owning entity, when known),
/// returning the new root handle. `allocate_handle` advances the document's
/// handle counter — `next_handle()` only peeks, so reusing it would hand every
/// object the same handle and collapse the dictionary chain.
/// The entity a typed coordinate lands on while an object is asked for:
/// the nearest planar curve of the edited space within a small share of
/// that space's extent, the way a pick box takes the object under a click.
fn entity_at_typed_point(
    document: &document::Document,
    owner: Handle,
    point: glam::DVec3,
    keep: Option<fn(&document::EntityType) -> bool>,
    tolerance: Option<f64>,
    upright: bool,
) -> Option<Handle> {
    let mut extent = 0.0f64;
    let mut nearest: Option<(f64, Handle)> = None;
    for entity in document.entities() {
        let common = entity.common();
        // Only the kinds of object the prompt takes: a point on an
        // alignment drawn over its source polyline finds the alignment.
        if common.owner_handle != owner || keep.is_some_and(|keep| !keep(entity)) {
            continue;
        }
        let bounds = entity.as_entity().bounding_box();
        extent = extent
            .max((bounds.max.x - bounds.min.x).abs())
            .max((bounds.max.y - bounds.min.y).abs());
        // An alignment answers by its plan geometry.
        // So do lot lines and feature lines, by their edges in their site.
        let alignment = crate::modules::civil::point_intersect::alignment_curve(entity)
            .or_else(|| crate::modules::civil::point_intersect::site_line_curve(document, entity))
            .map(|curve| ocs_geom::geom2d::closest_point(&curve, [point.x, point.y]).distance);
        // In an upright UCS the objects above and below the point are as near
        // in plan as the one it is on: curves are measured in space there.
        // A centre mark is more than the line it is stored as.
        let marks_a_centre = matches!(entity, document::EntityType::Line(line)
            if document::entities::CenterMarkAssociation::read(&line.common.extended_data).is_some());
        let in_space = (upright && !marks_a_centre)
            .then(|| spatial_pick_distance(entity, point))
            .flatten();
        let distance =
            match alignment.or(in_space).or_else(|| crate::scene::viewport_dimension_pick::planar_pick_distance(entity, point)) {
                Some(distance) => distance,
                // A multileader answers by its leader lines and landings.
                None if matches!(entity, document::EntityType::MultiLeader(_)) => match entity {
                    document::EntityType::MultiLeader(ml) => {
                        crate::modules::annotate::mleader_edit::mleader_pick_distance(
                            ml,
                            document::types::Vector3::new(point.x, point.y, point.z),
                        )
                    }
                    _ => continue,
                },
                // A text answers by its extent, the way a click inside it picks
                // it; a point by its location.
                None if matches!(
                    entity,
                    document::EntityType::Text(_)
                        | document::EntityType::MText(_)
                        | document::EntityType::AttributeDefinition(_)
                        | document::EntityType::Point(_)
                ) =>
                {
                    let dx = (bounds.min.x - point.x)
                        .max(point.x - bounds.max.x)
                        .max(0.0);
                    let dy = (bounds.min.y - point.y)
                        .max(point.y - bounds.max.y)
                        .max(0.0);
                    dx.hypot(dy)
                }
                // An insert answers by the box of its expanded definition, the
                // way a click on its box picks it.
                None if matches!(entity, document::EntityType::Insert(_)) => {
                    let document::EntityType::Insert(insert) = entity else {
                        continue;
                    };
                    let Some(world) = crate::app::helpers::insert_world_bounds(document, insert)
                    else {
                        continue;
                    };
                    let dx = (world.min.x - point.x)
                        .max(point.x - world.max.x)
                        .max(0.0);
                    let dy = (world.min.y - point.y)
                        .max(point.y - world.max.y)
                        .max(0.0);
                    dx.hypot(dy)
                }
                // A COGO point answers by its location.
                None if crate::entities::civil::cogo_point_position(entity, document).is_some() => {
                    let p = crate::entities::civil::cogo_point_position(entity, document).unwrap_or_default();
                    p.truncate().distance(point.truncate())
                }
                // A 3D polyline answers by its edges in plan.
                None => match entity {
                    document::EntityType::Polyline3D(p) => {
                        let mut v: Vec<glam::DVec2> = p.vertices.iter().map(|v| glam::DVec2::new(v.position.x, v.position.y)).collect();
                        if p.is_closed() && v.len() > 2 {
                            v.push(v[0]);
                        }
                        let q = point.truncate();
                        let Some(d) = v
                            .windows(2)
                            .map(|w| {
                                let ab = w[1] - w[0];
                                let t = ((q - w[0]).dot(ab) / ab.length_squared().max(1e-24)).clamp(0.0, 1.0);
                                (w[0] + ab * t).distance(q)
                            })
                            .reduce(f64::min)
                        else {
                            continue;
                        };
                        d
                    }
                    // A sloping line answers by its plan too: the height under
                    // a coordinate typed without one is not that of the line.
                    document::EntityType::Line(_)
                    | document::EntityType::Ray(_)
                    | document::EntityType::XLine(_)
                        if !upright =>
                    {
                        match straight_plan_distance(entity, point.truncate()) {
                            Some(distance) => distance,
                            None => continue,
                        }
                    }
                    // A curve whose plane stands or slopes answers by its
                    // distance in space.
                    _ => match spatial_pick_distance(entity, point) {
                        Some(distance) => distance,
                        None => continue,
                    },
                },
            };
        // The others count the height between their box and the point.
        let distance = if upright && alignment.is_none() && in_space.is_none() {
            let (low, high) = match entity {
                document::EntityType::Insert(insert) => {
                    crate::app::helpers::insert_world_bounds(document, insert)
                        .map_or((bounds.min.z, bounds.max.z), |world| (world.min.z, world.max.z))
                }
                _ => (bounds.min.z, bounds.max.z),
            };
            distance.hypot((low - point.z).max(point.z - high).max(0.0))
        } else {
            distance
        };
        // Of objects equally near, the one drawn last (on top) is found:
        // an alignment over its source polyline, a line over an alignment.
        if nearest.is_none_or(|(best, _)| distance <= best) {
            nearest = Some((distance, common.handle));
        }
    }
    let tolerance = tolerance.unwrap_or((extent * 0.002).max(1.0e-9));
    nearest
        .filter(|(distance, _)| *distance <= tolerance)
        .map(|(_, handle)| handle)
}

/// How far `point` lies in plan from a line, a ray or a construction line.
fn straight_plan_distance(entity: &document::EntityType, point: glam::DVec2) -> Option<f64> {
    let (start, along, from, to) = match entity {
        document::EntityType::Line(l) => (l.start, l.end - l.start, 0.0, 1.0),
        document::EntityType::Ray(r) => (r.base_point, r.direction, 0.0, f64::INFINITY),
        document::EntityType::XLine(x) => {
            (x.base_point, x.direction, f64::NEG_INFINITY, f64::INFINITY)
        }
        _ => return None,
    };
    let start = glam::DVec2::new(start.x, start.y);
    let along = glam::DVec2::new(along.x, along.y);
    let length2 = along.length_squared();
    // One that stands upright is a point in plan.
    let t = if length2 > 0.0 {
        ((point - start).dot(along) / length2).clamp(from, to)
    } else {
        0.0
    };
    Some((start + along * t).distance(point))
}

/// How far `point` lies from a curve, height included.
fn spatial_pick_distance(entity: &document::EntityType, point: glam::DVec3) -> Option<f64> {
    let planar = crate::entities::curve::entity_curve(entity)?;
    let uv = planar.plane.project(point.to_array())?;
    let nearest = ocs_geom::geom2d::closest_point(&planar.curve, uv);
    Some(glam::DVec3::from_array(planar.plane.point_at(nearest.point)).distance(point))
}

/// Whether an object has no plan curve or extent for [`entity_at_typed_point`]
/// to measure, and so answers a typed coordinate by what it draws.
fn picked_by_drawn_lines(entity: &document::EntityType) -> bool {
    use document::EntityType as E;
    match entity {
        // A spline that lies in no plane.
        E::Spline(_) => return crate::entities::curve::entity_curve(entity).is_none(),
        // A wide polyline is also found on its band, off the centre line.
        E::LwPolyline(p) => {
            return p.constant_width > 0.0 || p.vertices.iter().any(|v| v.start_width > 0.0 || v.end_width > 0.0)
        }
        _ => {}
    }
    matches!(
        entity,
        E::Dimension(_)
            | E::Solid3D(_)
            | E::Region(_)
            | E::Body(_)
            | E::Surface(_)
            | E::Mesh(_)
            | E::PolyfaceMesh(_)
            | E::PolygonMesh(_)
            | E::Solid(_)
            | E::Face3D(_)
            | E::MLine(_)
            | E::Leader(_)
            | E::Table(_)
            | E::Tolerance(_)
            | E::Wipeout(_)
            | E::RasterImage(_)
            | E::Helix(_)
            | E::Shape(_)
            // By their frame, as a click finds them.
            | E::Viewport(_)
            | E::Underlay(_)
    )
}

/// The dimension, solid, region, face, multiline, table or other object
/// without a curve of its own whose drawn lines, fill or text a typed
/// coordinate lands on.
fn drawn_object_at_typed_point(
    scene: &crate::scene::Scene,
    owner: Handle,
    point: glam::DVec3,
    keep: Option<fn(&document::EntityType) -> bool>,
    tolerance: Option<f64>,
) -> Option<Handle> {
    let document = &scene.session.document;
    let is_target = |entity: &document::EntityType| {
        picked_by_drawn_lines(entity)
            && entity.common().owner_handle == owner
            && keep.is_none_or(|keep| keep(entity))
    };
    if !document.entities().any(is_target) {
        return None;
    }
    let tolerance = tolerance.unwrap_or_else(|| {
        // Without a view the pick box is a share of the drawing's extent, as
        // for the other objects.
        let extent = document
            .entities()
            .filter(|entity| entity.common().owner_handle == owner)
            .map(|entity| {
                let b = entity.as_entity().bounding_box();
                (b.max.x - b.min.x).abs().max((b.max.y - b.min.y).abs())
            })
            .fold(0.0, f64::max);
        (extent * 0.002).max(1.0e-9)
    });
    let p = point.truncate();
    if let Some(handle) = document.entities().filter(|entity| is_target(entity)).find_map(|entity| {
        let document::EntityType::Dimension(dim) = entity else {
            return None;
        };
        let (center, width, height, angle) = crate::entities::dimension::text_box(dim, document)?;
        let local = glam::DVec2::from_angle(-angle).rotate(p - glam::dvec2(center.x, center.y));
        (local.x.abs() <= width * 0.5 + tolerance && local.y.abs() <= height * 0.5 + tolerance)
            .then_some(entity.common().handle)
    }) {
        return Some(handle);
    }
    let candidates = scene.interaction_candidates_xy([
        p.x - tolerance,
        p.y - tolerance,
        p.x + tolerance,
        p.y + tolerance,
    ]);
    let mut nearest: Option<(f64, Handle)> = None;
    for wire in candidates.iter() {
        let Some(handle) = crate::scene::Scene::handle_from_wire_name(&wire.name) else {
            continue;
        };
        if !document.get_entity(handle).is_some_and(is_target) {
            continue;
        }
        let covers = |tris: &[[f32; 3]], lows: &[[f32; 3]]| {
            let corner = |k: usize| {
                let high = tris[k];
                let low = lows.get(k).copied().unwrap_or([0.0; 3]);
                glam::dvec2(high[0] as f64 + low[0] as f64, high[1] as f64 + low[1] as f64)
            };
            (0..tris.len() / 3).any(|t| {
                let [a, b, c] = [corner(3 * t), corner(3 * t + 1), corner(3 * t + 2)];
                let side = |from: glam::DVec2, to: glam::DVec2| (to - from).perp_dot(p - from);
                let (u, v, w) = (side(a, b), side(b, c), side(c, a));
                (b - a).perp_dot(c - a) != 0.0 && ((u >= 0.0 && v >= 0.0 && w >= 0.0) || (u <= 0.0 && v <= 0.0 && w <= 0.0))
            })
        };
        // An arrowhead is a fill: the line stops at its base. A wide polyline's
        // band is what a click on it tests.
        let wide = matches!(document.get_entity(handle), Some(document::EntityType::LwPolyline(_)));
        if covers(&wire.fill_tris, &wire.fill_tris_low) || (wide && covers(&wire.pick_tris, &wire.pick_tris_low)) {
            return Some(handle);
        }
        for index in 1..wire.points.len() {
            let a = wire.point_world(index - 1, 0.0).truncate();
            let b = wire.point_world(index, 0.0).truncate();
            if !a.is_finite() || !b.is_finite() {
                continue;
            }
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared().max(1e-24)).clamp(0.0, 1.0);
            let distance = (a + ab * t).distance(p);
            if distance <= tolerance && nearest.is_none_or(|(best, _)| distance <= best) {
                nearest = Some((distance, handle));
            }
        }
    }
    // Solids, regions and meshes draw by their edges, which are kept apart from
    // the wires.
    for (distance, handle) in scene.mesh_edges_near_xy(p, tolerance) {
        if document.get_entity(handle).is_some_and(is_target) && nearest.is_none_or(|(best, _)| distance <= best) {
            nearest = Some((distance, handle));
        }
    }
    nearest.map(|(_, handle)| handle)
}

// ── DIMSPACE helper ───────────────────────────────────────────────────────────

/// One MLEADERALIGN run, as the command gathered it.
struct MLeaderAlign {
    reference: Option<document::Handle>,
    mode: crate::modules::annotate::mleader_edit::MLeaderAlignMode,
    spacing: f64,
    from: glam::DVec3,
    to: glam::DVec3,
}

/// Where a multileader's content meets its leader: the end of its first
/// landing, drawn or not, else the stored content base point.
fn mleader_base(ml: &document::entities::MultiLeader) -> document::types::Vector3 {
    use crate::entities::multileader::{landing_end, meets_top_or_bottom};
    match ml.context.leader_roots.first() {
        Some(root) if meets_top_or_bottom(ml) => root.connection_point,
        Some(root) => landing_end(ml, root, 1.0),
        None => ml.context.content_base_point,
    }
}

/// A place of the drawing seen from the front of `plane`.
fn seen_in(plane: WorkingPlane, at: document::types::Vector3) -> glam::DVec2 {
    plane.to_local(dvec(at)).truncate()
}

/// Move a multileader's content (and the landings that hold it) by `shift` along
/// `plane`; the arrowheads stay where they point.
fn shift_mleader_content(
    ml: &mut document::entities::MultiLeader,
    plane: WorkingPlane,
    shift: glam::DVec2,
) {
    let shift = vector(plane.vector_to_world(shift.extend(0.0)));
    crate::entities::multileader_block::move_the_block(ml, shift);
    let ctx = &mut ml.context;
    for point in [&mut ctx.content_base_point, &mut ctx.text_location] {
        *point = *point + shift;
    }
    for root in &mut ctx.leader_roots {
        root.connection_point = root.connection_point + shift;
    }
}

/// Size of a multileader's content measured along `dir` of `plane`.
fn mleader_extent_along(
    ml: &document::entities::MultiLeader,
    plane: WorkingPlane,
    dir: glam::DVec2,
) -> f64 {
    let ctx = &ml.context;
    let height = match ml.content_type {
        document::entities::LeaderContentType::MText => {
            let lines = ctx.text_string.split("\\P").count().max(1) as f64;
            let h = if ctx.text_height > 0.0 {
                ctx.text_height
            } else {
                ml.text_height
            };
            h * (1.0 + (lines - 1.0) * 5.0 / 3.0 * ctx.line_spacing_factor.max(0.0))
        }
        _ => crate::entities::multileader::drawn_block_scale(ml).y.abs().max(1.0e-9),
    };
    let width = ctx.text_width.max(0.0);
    let td = plane.vector_to_local(dvec(ctx.text_direction));
    let (ux, uy) = {
        let l = (td.x * td.x + td.y * td.y).sqrt();
        if l > 1.0e-9 {
            (td.x / l, td.y / l)
        } else {
            (1.0, 0.0)
        }
    };
    width * (dir.x * ux + dir.y * uy).abs() + height * (-dir.x * uy + dir.y * ux).abs()
}

fn apply_mleader_align(
    scene: &mut crate::scene::Scene,
    handles: &[document::Handle],
    request: &MLeaderAlign,
) -> bool {
    use crate::modules::annotate::mleader_edit::MLeaderAlignMode as Mode;
    let leader =
        |scene: &crate::scene::Scene, h: document::Handle| match scene.session.document.get_entity(h) {
            Some(document::EntityType::MultiLeader(ml)) => Some((**ml).clone()),
            _ => None,
        };
    // They are lined up as the plane of the one they go by is seen.
    let first = request.reference.or(handles.first().copied());
    let first = first.and_then(|h| leader(scene, h));
    let plane = first.map_or(Default::default(), |ml| coordinates_of(&ml));
    let seen = |at| seen_in(plane, at);
    let (from, to) = (seen(vector(request.from)), seen(vector(request.to)));
    let mut moves: Vec<(document::Handle, glam::DVec2)> = Vec::new();
    match request.mode {
        Mode::Distribute => {
            let (a, b) = (from, to);
            let span = b - a;
            if span.length_squared() <= 1.0e-18 {
                return false;
            }
            let mut order: Vec<(f64, document::Handle, glam::DVec2)> = handles
                .iter()
                .filter_map(|&h| leader(scene, h).map(|ml| (h, seen(mleader_base(&ml)))))
                .map(|(h, base)| ((base - a).dot(span), h, base))
                .collect();
            order.sort_by(|x, y| x.0.total_cmp(&y.0));
            let last = order.len().saturating_sub(1).max(1) as f64;
            for (k, (_, h, base)) in order.into_iter().enumerate() {
                let target = a + span * (k as f64 / last);
                moves.push((h, target - base));
            }
        }
        Mode::Parallel => {
            let Some(reference) = request.reference.and_then(|h| leader(scene, h)) else {
                return false;
            };
            let segment = |ml: &document::entities::MultiLeader| {
                let root = ml.context.leader_roots.first()?;
                let line = root.lines.first()?;
                let start = *line.points.last()?;
                let end = crate::entities::multileader::leader_end(ml, root, 1.0);
                Some((seen(start), seen(end)))
            };
            let Some((ra, rb)) = segment(&reference) else {
                return false;
            };
            let Some(dir) = (rb - ra).try_normalize() else {
                return false;
            };
            for &h in handles {
                if Some(h) == request.reference {
                    continue;
                }
                let Some(ml) = leader(scene, h) else { continue };
                let Some((a, b)) = segment(&ml) else { continue };
                let target = a + dir * (b - a).length();
                moves.push((h, target - b));
            }
        }
        Mode::UseCurrent | Mode::Spacing => {
            let Some(reference) = request.reference.and_then(|h| leader(scene, h)) else {
                return false;
            };
            let origin = seen(mleader_base(&reference));
            let Some(dir) = (to - origin).try_normalize() else {
                return false;
            };
            let mut along: Vec<(f64, document::Handle, glam::DVec2, f64)> = handles
                .iter()
                .filter(|&&h| Some(h) != request.reference)
                .filter_map(|&h| leader(scene, h).map(|ml| (h, ml)))
                .map(|(h, ml)| {
                    let base = seen(mleader_base(&ml));
                    (
                        (base - origin).dot(dir),
                        h,
                        base,
                        mleader_extent_along(&ml, plane, dir),
                    )
                })
                .collect();
            if request.mode == Mode::UseCurrent {
                for (t, h, base, _) in along {
                    moves.push((h, origin + dir * t - base));
                }
            } else {
                along.sort_by(|x, y| x.0.total_cmp(&y.0));
                let reference_extent = mleader_extent_along(&reference, plane, dir);
                // Ahead of the reference, then behind it, each content one
                // spacing clear of the one before.
                let mut position = 0.0;
                let mut previous = reference_extent;
                for (_, h, base, extent) in along.iter().filter(|e| e.0 >= 0.0) {
                    position += previous + request.spacing;
                    previous = *extent;
                    moves.push((*h, origin + dir * position - *base));
                }
                let mut position = 0.0;
                for (_, h, base, extent) in along.iter().rev().filter(|e| e.0 < 0.0) {
                    position -= extent + request.spacing;
                    moves.push((*h, origin + dir * position - *base));
                }
            }
        }
    }
    let mut changed = Vec::new();
    for (handle, shift) in moves {
        if shift.length_squared() <= 1.0e-24 {
            continue;
        }
        if let Some(document::EntityType::MultiLeader(ml)) = scene.session.document.get_entity_mut(handle) {
            shift_mleader_content(ml, plane, shift);
            changed.push((handle, crate::scene::ChangeKind::Modified));
        }
    }
    if !changed.is_empty() {
        scene.bump_entities(&changed);
    }
    !changed.is_empty()
}

/// Which of the gathered contents the leader joins, and whether it comes from the
/// right: from the side its `arrow` is on, to that end of the first row or to the
/// foot of a column (measured).
fn joined_by_the_leader(
    centres: &[glam::DVec2],
    column: bool,
    arrow: Option<f64>,
) -> (usize, bool) {
    let first_row = centres.iter().take_while(|at| column || at.y == centres[0].y);
    let last = first_row.count() - 1;
    let middle = (centres[0].x + centres[last].x) * 0.5;
    let from_the_right = arrow.is_some_and(|x| x > middle);
    let joined = if column || from_the_right { last } else { 0 };
    (joined, from_the_right)
}

/// Lay block multileaders out from `point` in a row, a column or wrapped
/// rows; the last one selected lends its leader to the collection, the rest
/// lose theirs.
fn apply_mleader_collect(
    scene: &mut crate::scene::Scene,
    handles: &[document::Handle],
    point: glam::DVec3,
    layout: crate::modules::annotate::mleader_edit::MLeaderCollectLayout,
) -> bool {
    use crate::entities::multileader_block::{change_in, stand_alone, take_the_landing};
    use crate::entities::multileader_text::settle;
    use crate::modules::annotate::mleader_edit::MLeaderCollectLayout as Layout;
    let sizes: Vec<(document::Handle, glam::DVec2)> = handles
        .iter()
        .filter_map(|&h| {
            let document::EntityType::MultiLeader(ml) = scene.session.document.get_entity(h)? else {
                return None;
            };
            let name = ml
                .block_content_handle
                .and_then(|bh| scene.session.document.block_records.iter().find(|b| b.handle == bh))
                .map(|b| b.name.clone())?;
            let bounds = crate::app::helpers::block_definition_bounds(&scene.session.document, &name)?;
            let scale = crate::entities::multileader::drawn_block_scale(ml);
            Some((
                h,
                glam::DVec2::new(
                    (bounds.max.x - bounds.min.x) * scale.x.abs(),
                    (bounds.max.y - bounds.min.y) * scale.y.abs(),
                ),
            ))
        })
        .collect();
    if sizes.is_empty() {
        return false;
    }
    let leader_source = *handles.last().unwrap_or(&sizes[0].0);
    let (lent, plane) = match scene.session.document.get_entity(leader_source) {
        Some(document::EntityType::MultiLeader(ml)) => {
            (ml.context.leader_roots.first().cloned(), coordinates_of(ml))
        }
        _ => (None, Default::default()),
    };
    // They stand in the plane of the one that lends its leader.
    let point = plane.to_local(point);
    // Content centres, from the picked point.
    let mut centres = Vec::new();
    let (mut x, mut y, mut row_height) = (point.x, point.y, 0.0f64);
    for (index, (_, size)) in sizes.iter().enumerate() {
        match layout {
            Layout::Vertical => {
                if index > 0 {
                    y -= sizes[index - 1].1.y * 0.5 + size.y * 0.5;
                }
                centres.push(glam::DVec2::new(point.x, y));
            }
            Layout::Horizontal | Layout::Wrap(_) | Layout::WrapNumber(_) => {
                if index > 0 {
                    x += sizes[index - 1].1.x * 0.5 + size.x * 0.5;
                }
                let wrap = match layout {
                    Layout::Wrap(width) => width > 0.0 && x + size.x * 0.5 - point.x > width,
                    Layout::WrapNumber(count) => index % count.max(1) as usize == 0,
                    _ => false,
                };
                if wrap && index > 0 {
                    x = point.x;
                    y -= row_height;
                    row_height = 0.0;
                }
                row_height = row_height.max(size.y);
                centres.push(glam::DVec2::new(x, y));
            }
        }
    }
    let arrow = lent.as_ref().and_then(|root| root.lines.first()?.points.first());
    let arrow = arrow.map(|at| seen_in(plane, *at).x);
    let column = layout == Layout::Vertical;
    let (carrier, from_the_right) = joined_by_the_leader(&centres, column, arrow);
    let lent = lent.map(|mut root| {
        if (plane.vector_to_local(dvec(root.direction)).x < 0.0) != from_the_right {
            root.direction = root.direction * -1.0;
        }
        root
    });
    let mut changed = Vec::new();
    for (index, ((handle, _), centre)) in sizes.iter().zip(&centres).enumerate() {
        change_in(&mut scene.session.document, *handle, |ml, document| {
            // An older version may have left the block elsewhere than it is drawn.
            settle(ml, document);
            let shift = *centre - seen_in(plane, ml.context.block_content_location);
            shift_mleader_content(ml, plane, shift);
            match &lent {
                _ if index != carrier => stand_alone(ml, document),
                Some(root) => {
                    ml.context.leader_roots = vec![root.clone()];
                    take_the_landing(ml, document);
                }
                None => {}
            }
        });
        changed.push((*handle, crate::scene::ChangeKind::Modified));
    }
    scene.bump_entities(&changed);
    true
}
