//! How the application handles `TabMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::TabMsg;

impl OpenCADStudio {
    pub(super) fn update_tab(&mut self, msg: TabMsg) -> Task<Message> {
        match msg {
            // ── Document tabs ─────────────────────────────────────────────
            TabMsg::New => {
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.close_table_cell_editor();
                // Preserve the outgoing drawing's Ortho / running OSNAP.
                self.stamp_header_sysvars(self.active_tab);
                // The quad does not survive the switch to the fresh
                // drawing either (same TabSwitch rule): its window state
                // is per-tab while the panels are app-global.
                self.close_quad();
                self.tab_counter += 1;
                let new_tab = super::super::tab_document::DocumentTab::new_drawing(self.tab_counter);
                self.tabs.push(new_tab);
                self.active_tab = self.tabs.len() - 1;
                let idx = self.active_tab;
                // A fresh drawing inherits the app's current Ortho / OSNAP so
                // creating one doesn't silently reset them (its header default is
                // 0 = no snaps); saving then persists them into the file.
                self.stamp_header_sysvars(idx);
                self.apply_display_defaults(idx);
                self.sync_ribbon_layers();
                self.sync_ribbon_styles();
                // #21: reset ribbon Color / Linetype / Lineweight to the
                // fresh tab's defaults (ByLayer) instead of inheriting the
                // previous tab's last selection.
                self.sync_ribbon_from_selection();
                // A fresh drawing starts with grid/snap off (its tile defaults).
                self.adopt_view_display(self.active_tab);
                // QNEW: start from the default template when one is set (#1113).
                let template = self.prefs.qnew_template.trim().to_string();
                if !template.is_empty() {
                    match self.apply_template(&template) {
                        Ok(_) => {
                            self.tabs[idx].dirty = false;
                            self.refresh_layer_panel();
                            self.sync_ribbon_styles();
                        }
                        Err(error) => self
                            .command_line
                            .push_error(error["error"].as_str().unwrap_or("template")),
                    }
                }
                Task::none()
            }
            TabMsg::Switch(idx) => {
                self.doc_tabs_ui.doc_tab_layouts = None;
                if idx != self.active_tab {
                    self.close_table_cell_editor();
                    self.release_pointer_navigation();
                }
                if self.dialog_open(super::super::ModalKind::Recovery) {
                    return Task::none();
                }
                if idx < self.tabs.len() && idx != self.active_tab && self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.layout_ui.layout_list_open = false;
                self.layout_ui.layout_rename_state = None;
                for tab in &mut self.tabs {
                    tab.properties.open_block_picker = None;
                    tab.properties.open_choice = None;
                }
                self.block_dialogs.block_picker_dismissed = false;
                if idx < self.tabs.len() {
                    if idx != self.active_tab {
                        // The attribute editor is tab-scoped; leaving its tab
                        // drops it (its handle is that document's, not this one's).
                        self.cancel_attr_editor();
                        // Tool dialogs working on the outgoing drawing close
                        // with it; program-wide ones (Options, …) stay.
                        self.close_document_tools(None);
                        // The quad is cursor UI: like the legacy menu on the
                        // disrupted transitions, it does not ride a tab
                        // switch (its per-tab window state rides
                        // app-global panels, so leaving it open would let a
                        // pick re-target the outgoing drawing's handles).
                        self.close_quad();
                        // The Block Properties Table list is tab-scoped for the
                        // same reason: it names an insert of the outgoing drawing.
                        self.table_edit_ui.table_popup = None;
                        // Persist the outgoing drawing's Ortho / running OSNAP
                        // before leaving it, so switching back restores them.
                        let prev = self.active_tab;
                        self.stamp_header_sysvars(prev);
                    }
                    self.active_tab = idx;
                    if self.tabs[idx].is_start {
                        self.ribbon.close_dropdown();
                    }
                    if self.tabs[idx].is_start
                        && matches!(
                            self.active_modal,
                            Some(
                                super::super::ModalKind::LayoutManager
                                    | super::super::ModalKind::LayerStateManager
                                    | super::super::ModalKind::LayerStateEditor
                            )
                        )
                    {
                        self.close_active_modal();
                    } else if self.active_modal == Some(super::super::ModalKind::LayerStateEditor) {
                        self.close_active_modal();
                    } else if self.active_modal == Some(super::super::ModalKind::LayerStateManager) {
                        let mut names: Vec<String> = self.tabs[idx]
                            .scene
                            .session.document
                            .layer_states()
                            .into_iter()
                            .map(|state| state.name)
                            .collect();
                        names.sort_by_key(|name| name.to_lowercase());
                        self.load_layer_state_editor(names.into_iter().next());
                    }
                    self.sync_ribbon_layers();
                    self.sync_ribbon_styles();
                    // #21: also re-seed ribbon Color / Linetype / Lineweight
                    // from the newly active tab so they reflect that doc's
                    // CECOLOR / CELTYPE / CELWEIGHT (or its current selection
                    // if there is one), not the prior tab's choice.
                    self.sync_ribbon_from_selection();
                    // Grid/snap follow the newly active drawing's viewport.
                    self.adopt_view_display(idx);
                    // Ortho / running OSNAP follow the newly active drawing.
                    self.adopt_header_sysvars(idx);
                    // Shared CJK ideographs follow the newly active drawing's
                    // language; re-tessellate if it differs from the last. (#141)
                    if crate::scene::text::web_font::set_cjk_lang_from_codepage(
                        &self.tabs[idx].scene.session.document.header.code_page,
                    ) {
                        crate::scene::text::ttf_glyph::clear_fallback_cache();
                        self.tabs[idx].scene.invalidate_text_geometry_dependencies();
                    }
                }
                Task::none()
            }
            TabMsg::Reorder { from, to, after } => {
                // The layouts list belongs to a tab index the move shifts.
                self.doc_tabs_ui.doc_tab_layouts = None;
                let Some(insertion) = reorder_insertion_index(from, to, after, self.tabs.len())
                else {
                    return Task::none();
                };
                if self.tabs.get(from).is_some_and(|tab| tab.is_start)
                    || self.tabs.get(to).is_some_and(|tab| tab.is_start)
                {
                    return Task::none();
                }

                let active_id = self.tabs[self.active_tab].id;
                let moved = self.tabs.remove(from);
                self.tabs.insert(insertion, moved);
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == active_id) {
                    self.active_tab = index;
                }
                self.doc_tabs_ui.hovered_doc_tab = None;
                Task::none()
            }
            TabMsg::Close(tab_id) => {
                if self
                    .table_edit_ui.table_cell_editor
                    .as_ref()
                    .is_some_and(|cell| cell.tab_id == tab_id)
                {
                    self.close_table_cell_editor();
                }
                self.doc_tabs_ui.hovered_doc_tab = None;
                self.doc_tabs_ui.doc_tab_layouts = None;
                self.release_pointer_navigation();
                // Resolve the stable id when the message is handled, not when
                // it was built: an earlier close in the same batch may have
                // shifted or removed the tab a captured index referred to.
                match self.tabs.iter().position(|tab| tab.id == tab_id) {
                    Some(idx) => self.on_tab_close(idx),
                    // Already closed by an earlier message — nothing to do.
                    None => Task::none(),
                }
            }
        }
    }
}
