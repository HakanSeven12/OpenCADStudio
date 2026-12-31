//! Consumer UI and history for the existing External References Details pane.
use super::*;
use crate::io::xref::ifc_slice::{self, method_review, reload_policy};
use crate::ui::window::{
    ifc_xref_details::{DrawingMethod, IfcDetailsState},
    xref_manager::{XrefMsg, XrefRowId},
};
use document::Handle;

impl OpenCADStudio {
    fn ifc_row_block(&self, row: &XrefRowId) -> Option<Handle> {
        let panel = &self.xref_ui.xref_manager;
        if panel.source_tab_id != Some(self.tabs[self.active_tab].id) {
            return None;
        }
        let index = panel.row_index(row)?;
        if panel.nested.contains(&index) {
            return None;
        }
        let entry = panel.entries.get(index)?;
        let block = self.tabs[self.active_tab]
            .scene
            .session
            .document
            .block_records
            .iter()
            .find(|b| b.handle.value() == entry.key && b.xref_path == row.saved_path)?;
        ifc_slice::is_ifc(std::path::Path::new(&block.xref_path)).then_some(block.handle)
    }

    pub(crate) fn sync_ifc_reference_review(&mut self) {
        let i = self.active_tab;
        if !self.ifc_review_scope.is_some_and(|(tab, generation, _)| {
            tab == self.tabs[i].id && generation == self.tabs[i].document_generation
        }) {
            self.xref_ui.ifc_method_review = None;
            self.xref_ui.xref_manager.ifc_details = None;
            self.ifc_review_scope = None;
            return;
        }
        let valid = self.xref_ui.ifc_method_review.as_ref().is_some_and(
            |(tab, generation, _, row, review)| {
                *tab == self.tabs[i].id
                    && *generation == self.tabs[i].document_generation
                    && self.ifc_row_block(row).is_some()
                    && review.is_current(&self.tabs[i].scene.session.document)
            },
        );
        if valid {
            return;
        }
        self.xref_ui.ifc_method_review = None;
        let Some(mut state) = self.xref_ui.xref_manager.ifc_details.take() else {
            return;
        };
        let Some(block) = self.ifc_row_block(&state.row) else {
            return;
        };
        let doc = &self.tabs[i].scene.session.document;
        state.accepted_diagnostics = ifc_slice::continuity::storage::read_snapshot(doc, block)
            .ok()
            .flatten()
            .and_then(|p| p.diagnostics);
        state.affected_dimensions = ifc_slice::unresolved_dimensions(doc, Some(block)).len();
        state.affected_points = ifc_slice::unresolved(doc, None, Some(block));
        state.expected_dimensions = 0;
        state.expected_points = 0;
        state.legacy = ifc_slice::view_requests(doc)
            .get(&block)
            .and_then(|v| v.as_ref().ok())
            .is_some_and(|v| !v.is_tracked());
        state.selected = match reload_policy::choice(doc, block) {
            Ok(Some(reload_policy::Choice::Legacy)) => Some(DrawingMethod::Legacy),
            Ok(Some(reload_policy::Choice::Current)) => Some(DrawingMethod::Current),
            _ if !state.legacy => Some(DrawingMethod::Current),
            _ => None,
        };
        state.remembered = state.selected;
        state.current_available = false;
        state.partial_projection = false;
        state.legacy_available = false;
        // A still-running inspection has its own generation guard; retaining
        // its loading state is safe only while its original tab stays current.
        self.xref_ui.xref_manager.ifc_details = Some(state);
    }

    pub(crate) fn select_ifc_reference_details(&mut self) -> Task<Message> {
        let panel = &self.xref_ui.xref_manager;
        let row = panel
            .anchor
            .and_then(|i| panel.entries.get(i))
            .map(|e| XrefRowId::of(e.key, &e.saved_path));
        let Some(row) = row.filter(|r| self.ifc_row_block(r).is_some()) else {
            self.ifc_inspections.clear_pending();
            self.ifc_review_scope = None;
            self.xref_ui.ifc_method_review = None;
            self.xref_ui.xref_manager.ifc_details = None;
            return Task::none();
        };
        let tab = &self.tabs[self.active_tab];
        if self.xref_ui.ifc_method_review.as_ref().is_some_and(
            |(id, generation, _, cached, review)| {
                *id == tab.id
                    && *generation == tab.document_generation
                    && cached == &row
                    && review.is_current(&tab.scene.session.document)
            },
        ) {
            return Task::none();
        }
        self.inspect_ifc_reference(row)
    }

    pub(crate) fn choose_ifc_reference_method(
        &mut self,
        row: XrefRowId,
        method: DrawingMethod,
    ) -> Task<Message> {
        // Applying a method consumes the guarded candidate. A later choice
        // starts a new inspection when necessary, while an existing current
        // review is reused. Keep the person's choice across that inspection.
        let task = self.select_ifc_reference_details();
        if let Some(state) = self
            .xref_ui
            .xref_manager
            .ifc_details
            .as_mut()
            .filter(|s| s.row == row)
        {
            state.selected = Some(method);
        }
        task
    }

    pub(crate) fn inspect_ifc_reference(&mut self, row: XrefRowId) -> Task<Message> {
        if self.xref_ui.xref_manager.ifc_details.as_ref()
            .is_some_and(|s| s.row == row && s.applying)
        {
            return Task::none();
        }
        let Some(block) = self.ifc_row_block(&row) else {
            return Task::none();
        };
        let tab = &self.tabs[self.active_tab];
        let (ticket, start) = self.ifc_inspections.request((
            tab.id,
            tab.document_generation,
            tab.edit_revision,
            row.clone(),
        ));
        let generation = ticket.id;
        self.ifc_review_scope = Some((tab.id, tab.document_generation, generation));
        if !start
            && self
                .xref_ui
                .xref_manager
                .ifc_details
                .as_ref()
                .is_some_and(|s| s.row == row && s.generation == generation && s.loading)
        {
            return Task::none();
        }
        self.xref_ui.ifc_method_review = None;
        let doc = &tab.scene.session.document;
        let legacy = ifc_slice::view_requests(doc)
            .get(&block)
            .and_then(|v| v.as_ref().ok())
            .is_some_and(|v| !v.is_tracked());
        let selected = match reload_policy::choice(doc, block) {
            Ok(Some(reload_policy::Choice::Legacy)) => Some(DrawingMethod::Legacy),
            Ok(Some(reload_policy::Choice::Current)) => Some(DrawingMethod::Current),
            _ if !legacy => Some(DrawingMethod::Current),
            _ => None,
        };
        self.xref_ui.xref_manager.ifc_details = Some(IfcDetailsState {
            row,
            generation,
            loading: true,
            applying: false,
            legacy,
            selected,
            remembered: selected,
            current_available: false,
            partial_projection: false,
            legacy_available: false,
            geometry_warning: false,
            known_affected_objects: None,
            warnings: vec![],
            error: None,
            accepted_diagnostics: ifc_slice::continuity::storage::read_snapshot(doc, block)
                .ok()
                .flatten()
                .and_then(|p| p.diagnostics),
            affected_dimensions: ifc_slice::unresolved_dimensions(doc, Some(block)).len(),
            affected_points: ifc_slice::unresolved(doc, None, Some(block)),
            expected_dimensions: 0,
            expected_points: 0,
            details_open: false,
        });
        self.xref_ui.xref_manager.reveal_ifc_details();
        if start {
            self.spawn_ifc_inspection(ticket)
        } else {
            Task::none()
        }
    }

    fn spawn_ifc_inspection(
        &mut self,
        ticket: crate::app::ifc_inspection::InspectionTicket<(u64, u64, u64, XrefRowId)>,
    ) -> Task<Message> {
        let (tab_id, document_generation, revision, row) = ticket.key;
        let tab = &self.tabs[self.active_tab];
        let anchor = self
            .xref_ui
            .xref_manager
            .anchor
            .and_then(|i| self.xref_ui.xref_manager.entries.get(i))
            .map(|e| XrefRowId::of(e.key, &e.saved_path));
        let valid = tab.id == tab_id
            && tab.document_generation == document_generation
            && tab.edit_revision == revision
            && anchor.as_ref() == Some(&row)
            && self.ifc_review_scope == Some((tab_id, document_generation, ticket.id));
        let Some(block) = self.ifc_row_block(&row).filter(|_| valid) else {
            self.ifc_inspections.finish(ticket.id);
            return self.select_ifc_reference_details();
        };
        // Clone the document only for work that will really start. There is
        // one running inspection and at most one latest unstarted request.
        let doc = tab.scene.session.document.clone();
        let base = tab
            .current_path
            .as_deref()
            .and_then(std::path::Path::parent)
            .unwrap_or_else(|| std::path::Path::new("."))
            .to_path_buf();
        let generation = ticket.id;
        crate::app::update::background_task(
            "IFC source review",
            move || {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    method_review::prepare(&doc, block, &base)
                }))
                .unwrap_or_else(|_| {
                    Err("IFC inspection stopped unexpectedly. Check the source again.".into())
                })
            },
            move |result| {
                Message::Xref(XrefMsg::IfcReviewReady {
                    tab_id,
                    document_generation,
                    generation,
                    row,
                    result: Box::new(result),
                })
            },
        )
    }

    pub(crate) fn finish_ifc_reference_review(
        &mut self,
        tab_id: u64,
        document_generation: u64,
        generation: u64,
        row: XrefRowId,
        result: Result<method_review::MethodReview, String>,
    ) -> Task<Message> {
        if self
            .ifc_inspections
            .active()
            .is_none_or(|t| t.id != generation)
        {
            return Task::none();
        }
        let next = self.ifc_inspections.finish(generation);
        let tab = &self.tabs[self.active_tab];
        let target = self.ifc_review_scope == Some((tab_id, document_generation, generation))
            && tab.id == tab_id
            && tab.document_generation == document_generation
            && self.ifc_row_block(&row).is_some();
        if target {
            if let Some(state) = self
                .xref_ui
                .xref_manager
                .ifc_details
                .as_mut()
                .filter(|s| s.row == row && s.generation == generation)
            {
                state.loading = false;
                match result {
                    Ok(review) if review.is_current(&tab.scene.session.document) => {
                        state.legacy = review.legacy_method;
                        state.current_available = review.current.is_some();
                        state.legacy_available = review.legacy.is_some();
                        state.geometry_warning = review.geometry_warning;
                        state.known_affected_objects = review.known_affected_objects;
                        state.warnings = review.warnings.clone();
                        state.error = review.current_error.clone();
                        if let Some(current) = &review.current {
                            state.partial_projection = current.partial_projection;
                            state.expected_dimensions = current.new_unresolved_dimensions;
                            state.expected_points = current.new_unresolved_references;
                        }
                        self.xref_ui.ifc_method_review =
                            Some((tab_id, document_generation, generation, row, review));
                    }
                    Ok(_) => state.error = Some(crate::tr!("ifc-xref", "stale-review")),
                    Err(error) => state.error = Some(error),
                }
            }
        }
        if let Some(next) = next {
            self.spawn_ifc_inspection(next)
        } else {
            Task::none()
        }
    }

    pub(crate) fn apply_ifc_reference_method(&mut self, row: XrefRowId) -> Task<Message> {
        let Some(block) = self.ifc_row_block(&row) else {
            return Task::none();
        };
        let i = self.active_tab;
        if self.tabs[i].active_block_edit.is_some() {
            return Task::none();
        }
        let Some(state) = self
            .xref_ui
            .xref_manager
            .ifc_details
            .as_ref()
            .filter(|s| s.row == row && !s.loading)
        else {
            return Task::none();
        };
        let Some(choice) = state.selected else {
            return Task::none();
        };
        let Some((tab, generation, review_generation, review_row, _review)) =
            &self.xref_ui.ifc_method_review
        else {
            // The source may have become available since the last inspection.
            let task = self.inspect_ifc_reference(row);
            if let Some(state) = &mut self.xref_ui.xref_manager.ifc_details {
                state.selected = Some(choice);
            }
            return task;
        };
        if *tab != self.tabs[i].id
            || *generation != self.tabs[i].document_generation
            || *review_generation != state.generation
            || review_row != &row
        {
            return Task::none();
        }
        let choice = match choice {
            DrawingMethod::Legacy => reload_policy::Choice::Legacy,
            DrawingMethod::Current => reload_policy::Choice::Current,
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let generation = state.generation;
            if self.ifc_busy() {
                return Task::none();
            }
            let Some(state) = self.xref_ui.xref_manager.ifc_details.as_mut() else {
                return Task::none();
            };
            let Some((_, _, _, _, review)) = self.xref_ui.ifc_method_review.take() else {
                return Task::none();
            };
            state.loading = true;
            state.applying = true;
            state.error = None;
            self.prepare_ifc_work(
                crate::tr!("ifc-xref", "applying"),
                vec![row.saved_path.clone()],
                move |candidate, base| review.apply(candidate, base, choice).map(|_| ()),
                move |app, i, result| {
                    let Some(state) = app.xref_ui.xref_manager.ifc_details.as_mut()
                        .filter(|s| s.row == row && s.generation == generation && s.applying)
                    else {
                        app.command_line.push_error(&crate::tr!("ifc-xref", "job-stale"));
                        return;
                    };
                    state.applying = false;
                    state.loading = false;
                    match result {
                        Ok((candidate, ())) => app.accept_ifc_method(i, block, candidate),
                        Err(error) => {
                            app.command_line.push_error(&error);
                            state.error = Some(error);
                            state.details_open = true;
                            state.current_available = false;
                            state.legacy_available = false;
                        }
                    }
                },
            )
        }
        #[cfg(target_arch = "wasm32")]
        {
            let mut candidate = self.tabs[i].scene.session.document.clone();
            let base = self.tabs[i]
                .current_path
                .as_deref()
                .and_then(std::path::Path::parent)
                .unwrap_or_else(|| std::path::Path::new("."));
            if let Err(error) = _review.apply(&mut candidate, base, choice) {
                if let Some(state) = &mut self.xref_ui.xref_manager.ifc_details {
                    state.error = Some(error);
                    state.details_open = true;
                    state.current_available = false;
                    state.legacy_available = false;
                }
                self.xref_ui.ifc_method_review = None;
                return Task::none();
            }
            self.accept_ifc_method(i, block, candidate);
            Task::none()
        }
    }

    fn accept_ifc_method(&mut self, i: usize, block: Handle, candidate: document::Document) {
        // All source/target checks precede history. The saved choice, regenerated
        // content and attachment updates share one accepted undo transaction.
        self.push_undo_snapshot(i, "IFC-XREF-RELOAD");
        ifc_slice::continuity::transaction::commit_candidate(
            &mut self.tabs[i].scene.session.document,
            candidate,
        );
        self.tabs[i].xref_unloaded.remove(&block.value());
        self.tabs[i].xref_stat_cache.remove(&block.value());
        self.post_ref_op(i);
        self.refresh_xref_manager();
        self.command_line
            .push_output(&crate::tr!("ifc-xref", "method-applied"));
        // The accepted inspection already supplies its diagnostics. Do not
        // tessellate the same IFC again merely to repaint the accepted result.
        self.xref_ui.ifc_method_review = None;
        if let Some(state) = &mut self.xref_ui.xref_manager.ifc_details {
            state.loading = false;
            state.error = None;
            state.current_available = false;
            state.partial_projection = false;
            state.legacy_available = false;
        }
    }

    pub(crate) fn show_ifc_affected_dimensions(
        &mut self,
        row: XrefRowId,
        repair: bool,
    ) -> Task<Message> {
        let Some(block) = self.ifc_row_block(&row) else {
            return Task::none();
        };
        let i = self.active_tab;
        if self.tabs[i].active_block_edit.is_some() {
            return Task::none();
        }
        let all =
            ifc_slice::unresolved_dimensions(&self.tabs[i].scene.session.document, Some(block));
        if all.is_empty() {
            self.command_line
                .push_info(&crate::tr!("ifc-xref", "no-affected"));
            return Task::none();
        }
        let mut task = Task::none();
        if !all
            .iter()
            .any(|h| self.tabs[i].scene.entity_belongs_to_current_layout(*h))
        {
            // Navigate to the first affected layout using OCS's view-only
            // switch; do not make dimensions from other spaces editable.
            let doc = &self.tabs[i].scene.session.document;
            let target = all.iter().find_map(|h| {
                let entity = doc.get_entity(*h)?;
                let owner = entity.common().owner_handle;
                doc.objects
                    .values()
                    .find_map(|o| match o {
                        document::objects::ObjectType::Layout(layout)
                            if layout.block_record == owner && !owner.is_null() =>
                        {
                            Some(layout.name.clone())
                        }
                        _ => None,
                    })
                    .or_else(|| {
                        doc.block_records
                            .get("*Model_Space")
                            .filter(|b| b.handle == owner || b.entity_handles.contains(h))
                            .map(|_| "Model".into())
                    })
            });
            if let Some(layout) = target {
                task = self.on_layout_switch_view_only(layout);
            }
        }
        let handles: Vec<_> = all
            .into_iter()
            .filter(|h| self.tabs[i].scene.entity_belongs_to_current_layout(*h))
            .collect();
        self.tabs[i].scene.replace_selection_exact(&handles);
        self.tabs[i].scene.zoom_to_entities(&handles);
        self.refresh_properties();
        self.command_line.push_info(&crate::tr!(
            "ifc-xref",
            "selected",
            count = handles.len() as i64
        ));
        if repair && !handles.is_empty() {
            task = Task::batch([task, self.dispatch_command("DIMREASSOCIATE")]);
        }
        task
    }
}
