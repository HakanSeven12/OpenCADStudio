use super::*;
use super::super::util::*;

impl OpenCADStudio {
    /// A drawing closed while its save is writing closes once the save
    /// ends, instead of asking to save what is being saved (#5320).
    #[cfg(not(target_arch = "wasm32"))]
    fn close_when_saving(&mut self, tab_id: u64) {
        if self.file_jobs.close_when_saved.insert(tab_id) {
            self.command_line.push_info(
                crate::t!("The drawing closes when its save finishes.").as_ref(),
            );
        }
    }

    pub(in crate::app) fn begin_tab_close_queue(&mut self, tab_ids: Vec<u64>) -> Task<Message> {
        self.pending.pending_tab_closes.clear();
        self.pending.pending_tab_closes.extend(tab_ids);
        self.continue_tab_close_queue()
    }

    /// Close queued drawings until a dirty tab requires confirmation. Queue
    /// entries use stable document ids because removing an earlier tab changes
    /// every later vector index.
    pub(in crate::app) fn continue_tab_close_queue(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        while let Some(tab_id) = self.pending.pending_tab_closes.pop_front() {
            let Some(idx) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
                continue;
            };
            if self.tabs[idx].is_start || self.plugin_run_holds_tab(tab_id) {
                continue;
            }
            if self.tabs[idx].active_block_edit.is_some() || self.tabs[idx].block_test.is_some() {
                tasks.push(self.on_tab_close(idx));
                if self.pending.pending_block_close.is_some() || self.pending.pending_close.is_some() {
                    break;
                }
                continue;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.tabs[idx].dirty && self.manual_save_running(tab_id) {
                self.close_when_saving(tab_id);
                continue;
            }
            if self.tabs[idx].dirty && self.lifecycle.headless {
                // Nobody sees the save question: the drawing stays open.
                let name = self.drawing_file_name(idx);
                self.command_line.push_error(&format!(
                    "{name} has unsaved changes and stays open: save it, or CLOSE it."
                ));
                continue;
            }
            if self.tabs[idx].dirty {
                self.pending.pending_close = Some(crate::app::PendingClose::Tab(tab_id));
                tasks.push(self.open_unsaved_dialog_window());
                break;
            }
            tasks.push(self.on_tab_close(idx));
        }
        Task::batch(tasks)
    }

    /// Remove tab `idx` and run full cleanup (MText/tool/grip/attr/modal/automation
    /// teardown, autosave removal, and placed-position cleanup), preserving the active
    /// tab when closing a background tab.
    pub(in crate::app) fn close_tab_at(
        &mut self,
        idx: usize,
        return_id: Option<u64>,
        remove_web_autosave: bool,
    ) {
        if idx >= self.tabs.len() {
            return;
        }
        let prev_active_id = self.tabs.get(self.active_tab).map(|tab| tab.id);
        let closing_id = self.tabs[idx].id;
        #[cfg(windows)]
        let closing_document = !self.tabs[idx].is_start;
        let closing_was_active = idx == self.active_tab;

        self.cancel_attr_editor();
        self.table_edit_ui.table_popup = None;
        if self.focus_dialog(crate::app::ModalKind::InsertAttributes) {
            self.cancel_insert_attr_dialog();
            self.close_active_modal();
        }
        if closing_was_active {
            self.cancel_active_grip_edit();
            self.grip_edit.grip_pending = None;
            self.block_dialogs.visibility_popup = None;
            self.grip_edit.grip_popup = None;
            self.grip_edit.grip_hover = None;
            if self.mtext_editor.is_some() {
                self.mtext_cancel();
            }
            self.close_document_tools(None);
        }
        self.interaction_index.queued_interaction_indices
            .retain(|(tab_id, ..)| *tab_id != closing_id);
        let pinned = self
            .control
            .get_point
            .as_ref()
            .map(|s| s.document_id)
            .filter(|&id| id == closing_id)
            .or_else(|| {
                self.control
                    .user_select
                    .as_ref()
                    .map(|s| s.document_id)
                    .filter(|&id| id == closing_id)
            });
        if pinned.is_some() {
            self.resolve_get_point(None);
            self.resolve_user_select(false);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = std::fs::remove_file(self.autosave_target(idx));
        #[cfg(target_arch = "wasm32")]
        {
            crate::io::fs_access::drop_handle(closing_id);
            if remove_web_autosave && !crate::io::host_bridge::is_embed_mode() {
                let key = Self::web_autosave_key(&self.tabs[idx]);
                if self.web.web_autosave_in_flight {
                    self.web.web_autosave_clear_after.push(key);
                } else {
                    wasm_bindgen_futures::spawn_local(async move {
                        let _ = crate::io::web_autosave::remove(&key).await;
                    });
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = remove_web_autosave;

        crate::modules::draw::draw::attdef::session().forget_place_of(closing_id);
        crate::modules::annotate::text::forget_place_of(closing_id);

        if self.tabs.len() == 1 {
            self.tab_counter += 1;
            self.tabs[0] = crate::app::tab_document::DocumentTab::new_drawing(self.tab_counter);
            self.active_tab = 0;
            self.apply_display_defaults(0);
        } else {
            self.tabs.remove(idx);
            if let Some(target_id) = return_id {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == target_id) {
                    self.active_tab = index;
                    self.adopt_header_sysvars(index);
                } else {
                    self.active_tab = idx.min(self.tabs.len() - 1);
                    self.adopt_header_sysvars(self.active_tab);
                }
            } else if !closing_was_active {
                self.active_tab = prev_active_id
                    .and_then(|id| self.tabs.iter().position(|tab| tab.id == id))
                    .unwrap_or_else(|| self.active_tab.min(self.tabs.len() - 1));
            } else {
                self.active_tab = idx.min(self.tabs.len() - 1);
                self.adopt_header_sysvars(self.active_tab);
            }
        }

        // Grid and spacing follow the drawing that shows now, as at a switch.
        self.adopt_view_display(self.active_tab);
        self.ribbon
            .set_block_testing(self.tabs[self.active_tab].block_test.is_some());
        self.ribbon
            .set_block_editing(self.tabs[self.active_tab].active_block_edit.is_some());
        self.sync_ribbon_layers();
        self.sync_ribbon_styles();
        self.sync_ribbon_from_selection();
        self.release_point_clouds();
        #[cfg(not(target_arch = "wasm32"))]
        v4_support::on_tab_closed(closing_id);
        #[cfg(not(target_arch = "wasm32"))]
        self.persist_session_drawings();
        #[cfg(target_arch = "wasm32")]
        self.persist_web_session();
        #[cfg(windows)]
        if closing_document {
            // The tab has been dropped. An idle editor may not allocate
            // again soon enough for mimalloc's delayed arena purge.
            // The `mimalloc` crate links the C library but wraps no collect.
            // Naming the crate links it also into binaries that do not take
            // it as their allocator (the library's tests).
            use mimalloc as _;
            unsafe extern "C" {
                fn mi_collect(force: bool);
            }
            // SAFETY: This is mimalloc's thread-safe collection entry point.
            unsafe { mi_collect(true) };
        }
    }

    pub(in crate::app) fn on_tab_close(&mut self, idx: usize) -> Task<Message> {
        // The drawing a plugin command works on stays until it ends.
        let tab_id = self.tabs.get(idx).map(|tab| tab.id);
        if tab_id.is_some_and(|id| self.plugin_run_holds_tab(id)) {
            return Task::none();
        }
        let test_return_id = self
            .tabs
            .get(idx)
            .and_then(|tab| tab.block_test.as_ref())
            .map(|test| {
                if idx == self.active_tab {
                    test.source_id
                } else {
                    self.tabs[self.active_tab].id
                }
            });
        if test_return_id.is_some() {
            if idx == self.active_tab {
                self.cancel_active_grip_edit();
                self.grip_edit.grip_pending = None;
                self.block_dialogs.visibility_popup = None;
                self.table_edit_ui.table_popup = None;
                self.grip_edit.grip_popup = None;
                self.grip_edit.grip_hover = None;
            }
            self.tabs[idx].dirty = false;
        }
        // Start tab is fixed — close requests on it are no-ops.
        if self.tabs.get(idx).is_some_and(|t| t.is_start) {
            return Task::none();
        }
        if self
            .tabs
            .get(idx)
            .is_some_and(|tab| tab.active_block_edit.is_some())
        {
            return self.request_block_edit_close(
                idx,
                crate::app::block_editor::BlockEditContinuation::Tab(self.tabs[idx].id),
            );
        }
        // Closing a tab shifts indices / the active tab. The attribute
        // editor holds a document-local handle into one tab, so drop it
        // now rather than risk it applying to a different tab's document.
        self.cancel_attr_editor();
        // The Block Properties Table list names an insert of the tab being
        // closed, so it goes with that tab.
        self.table_edit_ui.table_popup = None;
        // The insertion attribute form parks a placement on the tab it belongs
        // to, so a closed tab has to take the form — and the placement — with it.
        if self.focus_dialog(crate::app::ModalKind::InsertAttributes) {
            self.cancel_insert_attr_dialog();
            self.close_active_modal();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(id) = tab_id.filter(|&id| {
            self.tabs[idx].dirty && test_return_id.is_none() && self.manual_save_running(id)
        }) {
            self.close_when_saving(id);
            return Task::none();
        }
        if self.tabs.get(idx).is_some_and(|t| t.dirty) {
            self.pending.pending_close = Some(crate::app::PendingClose::Tab(self.tabs[idx].id));
            return self.open_unsaved_dialog_window();
        }
        self.close_tab_at(idx, test_return_id, false);
        Task::none()
    }

}
