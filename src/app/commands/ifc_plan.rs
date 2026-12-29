use super::*;
use crate::ifc_plan;
mod placement;
use crate::ui::window::ifc_plan::preview::{Change, Event as PreviewEvent};
use crate::ui::window::ifc_plan::{IfcPlanDialog, IfcPlanMsg, IfcXrefTarget};
use crate::ui::window::ifc_plan::{Location, Output};
use crate::ui::window::import_dialogs::ImportDialogMsg;

fn message(event: IfcPlanMsg) -> Message {
    Message::ImportDialog(ImportDialogMsg::IfcPlan(event))
}

impl OpenCADStudio {
    pub(super) fn begin_ifc_plan(&mut self) -> Task<Message> {
        use crate::app::ModalKind::IfcPlan;
        if self.focus_dialog(IfcPlan) {
            return Task::none();
        }
        if let Some(previous) = &self.dialogs.import_dialogs.previous_ifc_plan {
            let mut state = IfcPlanDialog::from_previous(previous);
            if state.options.output == Output::Xref {
                state.options.output = Output::Lines;
            }
            let path = state.target.as_ref().unwrap().path.clone();
            self.bind_ifc_dialog(&mut state, path);
            self.dialogs.import_dialogs.ifc_plan = Some(state);
            self.active_modal = Some(IfcPlan);
            return self.refresh_ifc_preview(PreviewEvent::Refresh(Change::Release));
        }
        self.pick_ifc_plan()
    }

    fn pick_ifc_plan(&mut self) -> Task<Message> {
        use super::dgn_import::pick_from;
        use crate::app::ModalKind::IfcPlan;

        let ticket = self.start_window_read(IfcPlan);
        let picked = move |path| message(IfcPlanMsg::Picked(ticket, path));
        let dialog = crate::sys::file_dialog()
            .set_title(crate::tr!("ifc2plan", "title"))
            .add_filter("IFC (*.ifc)", &["ifc", "IFC"]);

        #[cfg(target_arch = "wasm32")]
        if self
            .dialogs
            .import_dialogs
            .ifc_plan
            .as_ref()
            .is_some_and(|state| state.options.output == Output::Xref)
        {
            return Task::perform(
                async move {
                    let handle = dialog.pick_file().await?;
                    let name = handle.file_name();
                    let bytes = std::sync::Arc::new(handle.read().await);
                    crate::io::xref::register_source(&name, bytes);
                    Some(name)
                },
                picked,
            );
        }

        #[cfg(target_os = "windows")]
        if let Some(owner) = self
            .tool_ui
            .tool_windows
            .iter()
            .find(|tool| tool.kind == IfcPlan)
            .and_then(|tool| tool.window)
        {
            return iced::window::run(owner, move |window| dialog.set_parent(window))
                .then(move |dialog| Task::perform(pick_from(dialog), picked));
        }
        Task::perform(pick_from(dialog), picked)
    }

    pub(super) fn read_ifc_plan(&mut self, path: &str) -> Task<Message> {
        self.read_ifc_plan_with_target(path, None)
    }

    pub(super) fn read_ifc_slice(&mut self, path: &std::path::Path) -> Task<Message> {
        let tab = &self.tabs[self.active_tab];
        self.read_ifc_slice_into(path, tab.id, tab.document_generation)
    }

    fn read_ifc_slice_into(
        &mut self,
        path: &std::path::Path,
        tab_id: u64,
        document_generation: u64,
    ) -> Task<Message> {
        if !crate::io::xref::ifc_slice::is_ifc(path) {
            self.command_line
                .push_error("Choose an IFC file with STEP content (.ifc).");
            return Task::none();
        }
        let Some(i) = self.import_target(tab_id, document_generation) else {
            return Task::none();
        };
        if self.tabs[i].ifccad_session.is_some() {
            self.command_line
                .push_error("Attach an IFC slice to a DWG or DXF drawing.");
            return Task::none();
        }
        let base = self.tabs[i]
            .current_path
            .as_deref()
            .and_then(std::path::Path::parent)
            .unwrap_or(std::path::Path::new("."));
        let resolved = crate::io::xref::resolve_path(&path.to_string_lossy(), base)
            .unwrap_or_else(|| path.to_path_buf());
        let target = IfcXrefTarget {
            path: resolved.clone(),
            tab_id,
            document_generation,
        };
        self.read_ifc_plan_with_target(&resolved.to_string_lossy(), Some(target))
    }

    fn read_ifc_plan_with_target(
        &mut self,
        path: &str,
        xref: Option<IfcXrefTarget>,
    ) -> Task<Message> {
        let filename = std::path::Path::new(path)
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .unwrap_or(path);
        self.close_active_modal();
        let mut state = IfcPlanDialog::new(filename.to_owned());
        #[cfg(target_arch = "wasm32")]
        let is_xref = xref.is_some();
        self.bind_ifc_dialog(&mut state, path.into());
        if let Some(target) = xref {
            state.target = Some(target);
            state.options.output = Output::Xref;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let cancel = state.load_cancellation();
        #[cfg(target_arch = "wasm32")]
        let worker = state.worker.clone();
        self.dialogs.import_dialogs.ifc_plan = Some(state);
        self.active_modal = Some(crate::app::ModalKind::IfcPlan);
        let ticket = self.start_window_read(crate::app::ModalKind::IfcPlan);
        let path = path.to_owned();
        #[cfg(target_arch = "wasm32")]
        {
            use ifc_plan::preview::web::{opened, Request};
            let bytes = if is_xref {
                crate::io::xref::registered_bytes(&path)
            } else {
                crate::scene::model::pdf_raster::source_bytes(&path)
            };
            let Some(bytes) = bytes else {
                return Task::done(message(IfcPlanMsg::Loaded(ticket,
                    Err(format!("Could not read IFC file: {path}")))));
            };
            let source = ifc_plan::source_basename(&path).to_owned();
            let pending = worker.request(Request::Open(source), &bytes);
            return Task::perform(
                async move { opened(pending.await?, &bytes) },
                move |result| Message::ToolWindowTask(
                    crate::app::ModalKind::IfcPlan,
                    Box::new(message(IfcPlanMsg::Loaded(ticket, result))),
                ),
            );
        }
        #[cfg(not(target_arch = "wasm32"))]
        crate::app::update::background_task(
            if self
                .dialogs
                .import_dialogs
                .ifc_plan
                .as_ref()
                .is_some_and(|s| s.options.output == Output::Xref)
            {
                crate::tr!("ifc-xref", "reading")
                    .trim_end_matches('…')
                    .to_owned()
            } else {
                "IFC2PLAN".to_owned()
            },
            move || {
                if cancel.is_cancelled() {
                    return Err("IFC preparation cancelled".into());
                }
                let bytes = crate::scene::model::pdf_raster::source_bytes(&path);
                let bytes = bytes.ok_or_else(|| format!("Could not read IFC file: {path}"))?;
                let source = ifc_plan::source_basename(&path);
                // Either import route can be selected once the model is loaded.
                let loaded = ifc_plan::load_model_for_dialog(&bytes, source, &cancel);
                loaded.map(std::sync::Arc::new)
            },
            move |result| {
                Message::ToolWindowTask(
                    crate::app::ModalKind::IfcPlan,
                    Box::new(message(IfcPlanMsg::Loaded(ticket, result))),
                )
            },
        )
    }

    pub(in crate::app) fn refresh_ifc_preview(&mut self, event: PreviewEvent) -> Task<Message> {
        use crate::app::ModalKind::IfcPlan;
        let Some(dialog) = self.dialogs.import_dialogs.ifc_plan.as_mut() else {
            return Task::none();
        };
        let (job, timer) = dialog.preview_step(event);
        let deliver = |event| Message::ToolWindowTask(
            IfcPlan,
            Box::new(message(IfcPlanMsg::Preview(event))),
        );
        #[cfg(target_arch = "wasm32")]
        let job = job.map(|(ticket, work)| Task::perform(
            work.run_web(&dialog.worker),
            move |result| deliver(PreviewEvent::Finished(ticket, result)),
        ));
        #[cfg(not(target_arch = "wasm32"))]
        let job = job.map(|(ticket, work)| crate::app::update::background_task(
            "IFC",
            move || work.run(),
            move |result| deliver(PreviewEvent::Finished(ticket, result)),
        ));
        let timer = timer.map(|ticket| Task::perform(
            crate::app::update::rest(std::time::Duration::from_millis(160)),
            move |_| deliver(PreviewEvent::Settled(ticket)),
        ));
        match (job, timer) {
            (Some(work), Some(delay)) => Task::batch([work, delay]),
            (Some(task), None) | (None, Some(task)) => task,
            (None, None) => Task::none(),
        }
    }

    pub(super) fn update_ifc_plan(&mut self, event: IfcPlanMsg) -> Task<Message> {
        let change = match &event {
            IfcPlanMsg::Preview(_) => None,
            IfcPlanMsg::Loaded(ticket, _) if !self.window_read_current(*ticket, crate::app::ModalKind::IfcPlan) => None,
            IfcPlanMsg::Loaded(..) | IfcPlanMsg::Storey(_) => Some(Change::Release),
            IfcPlanMsg::Height(_) | IfcPlanMsg::Depth(_) => Some(Change::Typed),
            _ => None,
        };
        let task = self.handle_ifc_plan(event);
        self.report_ifc_pick_error();
        if let Some(change) = change {
            return Task::batch([task, self.refresh_ifc_preview(PreviewEvent::Refresh(change))]);
        }
        task
    }

    fn handle_ifc_plan(&mut self, event: IfcPlanMsg) -> Task<Message> {
        use crate::app::ModalKind::IfcPlan;
        match event {
            IfcPlanMsg::Picked(ticket, Some(path)) if self.window_read_current(ticket, IfcPlan) => {
                if let Some((tab_id, generation)) = self
                    .dialogs
                    .import_dialogs
                    .ifc_plan
                    .as_ref()
                    .filter(|s| s.options.output == Output::Xref)
                    .and_then(|state| state.target.as_ref())
                    .map(|target| (target.tab_id, target.document_generation))
                {
                    return self.read_ifc_slice_into(
                        std::path::Path::new(&path),
                        tab_id,
                        generation,
                    );
                }
                // Start interactive imports like PDF placement. Explicit command
                // paths and XATTACH keep their existing origin defaults.
                let settings = self.dialogs.import_dialogs.ifc_plan.as_ref().map(|s| {
                    (s.options.clone(), s.height.clone(), s.depth.clone())
                });
                let task = self.read_ifc_plan(&path);
                if let Some(state) = self.dialogs.import_dialogs.ifc_plan.as_mut() {
                    if let Some((options, height, depth)) = settings {
                        let host = state.options.host_units;
                        state.options = options;
                        state.height = height;
                        state.depth = depth;
                        state.options.host_units = host;
                    } else {
                        state.options.location = Location::Pick;
                        state.options.layers = ifc_plan::layers::LayerMode::Object;
                    }
                }
                return task;
            }
            IfcPlanMsg::Picked(_, _) => return Task::none(),
            IfcPlanMsg::Loaded(ticket, _) | IfcPlanMsg::Generated(ticket, _)
                if !self.window_read_current(ticket, IfcPlan) =>
            {
                return Task::none()
            }
            IfcPlanMsg::XrefGenerated(ticket, _) if !self.window_read_current(ticket, IfcPlan) => {
                return Task::none();
            }
            _ => {}
        }
        let Some(state) = self
            .dialogs
            .import_dialogs
            .ifc_plan
            .as_mut()
            .filter(|s| self.active_modal == Some(IfcPlan)
                || (s.picked.is_some() && matches!(&event, IfcPlanMsg::Import | IfcPlanMsg::Generated(..) | IfcPlanMsg::XrefGenerated(..))))
        else {
            return Task::none();
        };
        match event {
            IfcPlanMsg::Preview(event) => return self.refresh_ifc_preview(event),
            IfcPlanMsg::Browse if !state.pending => return self.pick_ifc_plan(),
            IfcPlanMsg::Browse => {}
            IfcPlanMsg::Loaded(_, result) => {
                state.pending = false;
                match result {
                    Ok(model) => {
                        for warning in &model.preparation_warnings {
                            self.command_line
                                .push_output(&format!("IFC preparation: {warning}"));
                        }
                        let has_preparation_warnings = !model.preparation_warnings.is_empty();
                        state.set_model(model);
                        state.warning = has_preparation_warnings
                            .then(|| crate::tr!("ifc2plan", "geometry-warning"));
                    }
                    Err(error) => state.error = Some(error),
                }
            }
            IfcPlanMsg::Setting(action) => {
                if !state.pending {
                    state.change(action);
                    state.error = None;
                    state.picked = None;
                }
            }
            IfcPlanMsg::Storey(choice) if !state.pending => state.selected = Some(choice),
            IfcPlanMsg::Height(text) if !state.pending => state.height = text,
            IfcPlanMsg::Depth(text) if !state.pending => state.depth = text,
            IfcPlanMsg::Storey(_) | IfcPlanMsg::Height(_) | IfcPlanMsg::Depth(_) => {}
            IfcPlanMsg::Import => {
                if state.pending {
                    return Task::none();
                }
                let (Some((elevation, depth)), Some(model)) = (state.elevations(), &state.model)
                else {
                    return Task::none();
                };
                if !state.preview.can_insert(model, (elevation, depth)) {
                    return Task::none();
                }
                let model = model.clone();
                let Some(target) = state.target.as_ref() else {
                    return Task::none();
                };
                let tab = &self.tabs[self.active_tab];
                if target.tab_id != tab.id
                    || target.document_generation != tab.document_generation
                    || tab.scene.session.document.header.insertion_units != state.options.host_units
                {
                    state.error = Some(crate::tr!("ifc-xref", "job-stale"));
                    return Task::none();
                }
                if state.vertical.is_some() && state.options.output == Output::Xref {
                    state.error = Some(crate::tr!("ifc2plan", "vertical-origin"));
                    return Task::none();
                }
                if state.options.output == Output::Xref && tab.ifccad_session.is_some() {
                    state.error = Some("Attach an IFC slice to a DWG or DXF drawing.".into());
                    return Task::none();
                }
                let as_view = state.options.output == Output::View;
                if state.options.rotation_degrees().is_none() && !as_view {
                    return Task::none();
                }
                if state.options.location == Location::Pick && state.picked.is_none() {
                    return self.pick_ifc_insertion();
                }
                let Some(at) = state.position() else {
                    return Task::none();
                };
                if as_view {
                    let Some(vertical) = state.vertical else {
                        return Task::none();
                    };
                    let scale = state.options.scale.trim();
                    if !scale.is_empty() && crate::app::drawing_views::parse_scale(scale).is_none() {
                        state.error = Some(crate::t!("Enter a scale such as 1:10, 2:1 or 0.1.").into_owned());
                        state.picked = None;
                        return Task::none();
                    }
                    let ask = crate::app::drawing_views::IfcViewRequest {
                        model,
                        path: target.path.clone(),
                        vertical,
                        offset: elevation,
                        depth,
                        scale: state.options.scale.clone(),
                        layers: state.options.layers,
                        hatch: state.options.hatch_cut,
                        at: at.into(),
                    };
                    self.dialogs.import_dialogs.previous_ifc_plan = state.previous();
                    self.finish_ifc_dialog();
                    let i = self.active_tab;
                    if !self.in_paper_space(i) {
                        self.command_line.push_error(&crate::tr!("ifc2plan", "view-info"));
                        return Task::none();
                    }
                    return self.place_ifc_view(i, ask);
                }
                if state.options.output == Output::Xref {
                    let path = target.path.clone();
                    use crate::io::xref::ifc_slice;
                    let (Some(choice), Some(cut)) = (state.selected.as_ref(), state.cut_offset())
                    else {
                        return Task::none();
                    };
                    let mut view = match ifc_slice::tracked_view(&model, choice.index, cut, depth) {
                        Ok(view) => view,
                        Err(error) => {
                            state.error = Some(error);
                            return Task::none();
                        }
                    };
                    view.layers = state.options.layers;
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        if self.ifc_work.is_some() {
                            state.error = Some(crate::tr!("ifc-xref", "busy"));
                            return Task::none();
                        }
                    }
                    state.pending = true;
                    state.error = None;
                    #[cfg(target_arch = "wasm32")]
                    {
                        state.web_placement = Some(crate::ui::window::ifc_plan::WebPlacement::begin());
                    }
                    #[cfg(target_arch = "wasm32")]
                    let proofs = {
                        use ifc_plan::preview::web::{needs_features,Request};
                        needs_features(&model).then(||state.worker.request(Request::Features,&[]))
                    };
                    let preview = state.preview.full.take();
                    let ticket = self.start_window_read(IfcPlan);
                    #[cfg(not(target_arch = "wasm32"))]
                    return self.start_ifc_attachment(ticket, model, path, view, preview);
                    #[cfg(target_arch = "wasm32")]
                    return Task::perform(
                        async move {
                            // Yield for a paint before preparing the reference, then
                            // again before the atomic host installation. Keep the
                            // placement cursor independent of the CAD render loop.
                            use crate::app::update::rest;
                            use std::time::Duration;
                            rest(Duration::from_millis(40)).await;
                            if let Some(reply) = proofs {
                                ifc_plan::preview::web::accept_features(&model,reply.await?)?;
                                rest(Duration::from_millis(16)).await;
                            }
                            let ready = ifc_slice::prepare_preview_attachment(
                                &model, &path, &view,
                                preview.ok_or_else(|| crate::tr!("ifc2plan", "failed"))?,
                            )?;
                            rest(Duration::from_millis(40)).await;
                            Ok(std::sync::Arc::new(ready))
                        },
                        move |result| message(IfcPlanMsg::XrefGenerated(ticket, result)),
                    );
                }
                let filename = state.filename.clone();
                let vertical = state.vertical.is_some();
                let preview = (state.preview.full.take(), target.path.clone());
                state.pending = true;
                state.error = None;
                let ticket = self.start_window_read(IfcPlan);
                return crate::app::update::background_task(
                    "IFC2PLAN",
                    move || {
                        if let (Some(full), path) = preview {
                            #[cfg(target_arch = "wasm32")]
                            let _ = path;
                            #[cfg(not(target_arch = "wasm32"))]
                            let stamp = crate::io::edit_lock::FileFingerprint::capture(&path).ok();
                            #[cfg(not(target_arch = "wasm32"))]
                            if crate::io::stable_sha256_file(&path, stamp.as_ref()).as_deref()
                                != Some(model.source_revision())
                            {
                                return Err(crate::tr!("ifc-xref", "job-stale"));
                            }
                            return full.into_plan(&model, &filename, elevation, depth)
                                .map(std::sync::Arc::new);
                        }
                        if vertical {
                            return Err(crate::tr!("ifc2plan", "failed"));
                        }
                        ifc_plan::cad_plan(&model, &filename, elevation, depth)
                            .map(std::sync::Arc::new)
                    },
                    move |result| message(IfcPlanMsg::Generated(ticket, result)),
                );
            }
            IfcPlanMsg::Generated(_, result) => {
                state.pending = false;
                match result {
                    Ok(plan) => {
                        let plan = std::sync::Arc::unwrap_or_clone(plan);
                        for warning in &plan.warnings {
                            self.command_line
                                .push_output(&format!("IFC projection: {warning}"));
                        }
                        state.warning = (!plan.warnings.is_empty()
                            || state
                                .model
                                .as_ref()
                                .is_some_and(|m| !m.preparation_warnings.is_empty()))
                        .then(|| crate::tr!("ifc2plan", "geometry-warning"));
                        let Some(target) = &state.target else {
                            return Task::none();
                        };
                        let tab = &self.tabs[self.active_tab];
                        if target.tab_id != tab.id
                            || target.document_generation != tab.document_generation
                            || tab.scene.session.document.header.insertion_units
                                != state.options.host_units
                        {
                            state.error = Some(crate::tr!("ifc-xref", "job-stale"));
                            return Task::none();
                        }
                        let Some(point) = state.position() else {
                            return Task::none();
                        };
                        let (options, file, current, previous) = (
                            state.options.clone(),
                            state.filename.clone(),
                            state.current_layer.clone(),
                            state.previous(),
                        );
                        if let Err(e) =
                            self.insert_ifc_geometry(plan, options, point, &file, &current)
                        {
                            self.dialogs.import_dialogs.ifc_plan.as_mut().unwrap().error = Some(e);
                            return Task::none();
                        }
                        self.dialogs.import_dialogs.previous_ifc_plan = previous;
                        self.finish_ifc_dialog();
                    }
                    Err(error) => state.error = Some(error),
                }
            }
            IfcPlanMsg::XrefGenerated(_, result) => {
                #[cfg(target_arch = "wasm32")]
                let _placement = state.web_placement.take();
                state.pending = false;
                match result {
                    Ok(ready) => {
                        let Some(point) = state.position() else {
                            return Task::none();
                        };
                        let Some(degrees) = state.options.rotation_degrees() else {
                            return Task::none();
                        };
                        let Some((tab_id, generation)) = state
                            .target
                            .as_ref()
                            .map(|target| (target.tab_id, target.document_generation))
                        else {
                            return Task::none();
                        };
                        let Some(i) = self.import_target(tab_id, generation) else {
                            self.finish_ifc_dialog();
                            return Task::none();
                        };
                        if i != self.active_tab {
                            self.finish_ifc_dialog();
                            self.command_line.push_error(
                                "Attach cancelled: a different drawing became current while the reference was read.",
                            );
                            return Task::none();
                        }
                        let ready = std::sync::Arc::unwrap_or_clone(ready);
                        self.finish_ifc_dialog();
                        self.place_ifc_at(i, &ready.path, &ready.view, ready.read, point, degrees.to_radians());
                    }
                    Err(error) => state.error = Some(error),
                }
            }
            IfcPlanMsg::Picked(_, _) => {
                unreachable!()
            }
        }
        Task::none()
    }
}

impl OpenCADStudio {
    /// Update session flags only for rows that did not stop at an upgrade offer.
    pub(crate) fn finish_xref_reload_flags(
        &mut self,
        i: usize,
        keys: &[u64],
        upgrades: &[crate::io::xref::ifc_slice::continuity::runtime::PendingUpgrade],
        infos: &[crate::io::xref::XrefInfo],
    ) {
        for key in keys {
            let failed_ifc = self.tabs[i]
                .scene
                .session
                .document
                .block_records
                .iter()
                .find(|b| b.handle.value() == *key)
                .is_some_and(|b| {
                    crate::io::xref::ifc_slice::is_ifc(std::path::Path::new(&b.xref_path))
                        && !infos.iter().any(|r| {
                            r.name.eq_ignore_ascii_case(&b.name)
                                && r.status == crate::io::xref::XrefStatus::Loaded
                        })
                });
            if !failed_ifc && !upgrades.iter().any(|p| p.block.value() == *key) {
                // A successful explicit reload rebuilds this entire subtree.
                // Keep session overrides on other parents, including siblings
                // that happen to reference the same physical file.
                if self.tabs[i].scene.session.document.block_records.iter()
                    .find(|br| br.handle.value() == *key)
                    .is_some_and(|br| infos.iter().any(|r| {
                        r.name.eq_ignore_ascii_case(&br.name)
                            && r.status == crate::io::xref::XrefStatus::Loaded
                    }))
                {
                    let entries = &self.xref_ui.xref_manager.entries;
                    let mut parents = std::collections::HashSet::from([*key]);
                    loop {
                        let count = parents.len();
                        for entry in entries {
                            if entry.parent_key.is_some_and(|id| parents.contains(&id))
                                && parents.insert(entry.key)
                            {
                                self.tabs[i].xref_unloaded.remove_key(
                                    &crate::io::xref_model::UnloadKey::Nested(entry.key),
                                );
                            }
                        }
                        if parents.len() == count {
                            break;
                        }
                    }
                }
                self.tabs[i].xref_unloaded.remove(key);
                self.tabs[i].xref_stat_cache.remove(key);
            }
        }
        self.tabs[i].record_xref_reads(infos);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod upgrade_tests {
    use super::*;
    use crate::io::xref::{self, ifc_slice};
    use document::{
        objects::{
            AssocDimensionAssociation, AssocDimensionReference, AssociativeData, AssociativeObject,
            ObjectType,
        },
        types::Vector3,
        Document, EntityType, Handle,
    };

    fn setup() -> (OpenCADStudio, tempfile::TempDir, Handle) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("building.ifc");
        std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].current_path = Some(dir.path().join("host.dxf"));
        let model = ifc_plan::load_model(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
        let view = ifc_slice::View::new(&model, 0, 1.2, 1.5).unwrap();
        let doc = &mut app.tabs[i].scene.session.document;
        let mut block = document::tables::BlockRecord::new("IFC");
        block.handle = doc.allocate_handle();
        block.flags.is_xref = true;
        block.xref_path = path.to_string_lossy().into();
        let h = block.handle;
        doc.block_records.add(block).unwrap();
        xref::ensure_block_entities(doc, "IFC");
        let mut insert = document::entities::Insert::new("IFC", Vector3::ZERO);
        view.set_on_insert(&mut insert);
        let insert = doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        let mut infos = vec![];
        xref::merge_xref_reads(
            doc,
            vec![(
                "IFC".into(),
                path.to_string_lossy().into(),
                h,
                ifc_slice::from_model(&model, &path, &view).unwrap(),
            )],
            &mut infos,
            None,
        );
        assert_eq!(infos[0].status, xref::XrefStatus::Loaded);
        let copy = *ifc_slice::source_keys(doc, h)
            .unwrap()
            .keys()
            .next()
            .unwrap();
        let EntityType::Line(line) = doc.get_entity(copy).unwrap() else {
            panic!()
        };
        let p = (line.start + line.end) * 0.5;
        let dim =
            document::entities::DimensionLinear::horizontal(p, p + Vector3::new(100., 0., 0.));
        let dim = doc
            .add_entity(EntityType::Dimension(Box::new(
                document::entities::Dimension::Linear(dim),
            )))
            .unwrap();
        let a = doc.allocate_handle();
        let mut assoc = AssociativeObject::new("DIMASSOC", "AcDbDimAssoc");
        assoc.handle = a;
        assoc.data = AssociativeData::DimensionAssociation(AssocDimensionAssociation {
            dimension: dim,
            associativity: 1,
            references: [
                vec![AssocDimensionReference {
                    class_name: "AcDbOsnapPointRef".into(),
                    osnap_type: 10,
                    xrefs: vec![insert, copy],
                    main_subent_type: 1,
                    main_gs_marker: 0,
                    osnap_distance: 0.5,
                    osnap_point: p,
                    ..Default::default()
                }],
                vec![],
                vec![],
                vec![],
            ],
            ..Default::default()
        });
        doc.objects.insert(a, ObjectType::Associative(assoc));
        app.post_ref_op(i);
        (app, dir, h)
    }
    fn review_row(app: &mut OpenCADStudio) -> crate::ui::window::xref_manager::XrefRowId {
        let entry = app
            .xref_ui
            .xref_manager
            .entries
            .iter()
            .find(|e| e.name == "IFC")
            .unwrap();
        let row = crate::ui::window::xref_manager::XrefRowId::of(entry.key, &entry.saved_path);
        app.xref_ui
            .xref_manager
            .click_select(&row, crate::ui::window::xref_manager::SelectExtend::Single);
        row
    }
    fn offer(app: &mut OpenCADStudio, dir: &std::path::Path, h: Handle) {
        app.refresh_xref_manager();
        let row = review_row(app);
        let i = app.active_tab;
        let _task = app.inspect_ifc_reference(row.clone());
        let generation = app
            .xref_ui
            .xref_manager
            .ifc_details
            .as_ref()
            .unwrap()
            .generation;
        let review =
            ifc_slice::method_review::prepare(&app.tabs[i].scene.session.document, h, dir).unwrap();
        let _ = app.finish_ifc_reference_review(
            app.tabs[i].id,
            app.tabs[i].document_generation,
            generation,
            row,
            Ok(review),
        );
    }
    fn apply_method(
        app: &mut OpenCADStudio,
        method: crate::ui::window::ifc_xref_details::DrawingMethod,
    ) {
        let row = review_row(app);
        app.xref_ui
            .edit(crate::ui::window::xref_manager::XrefMsg::IfcMethodChoice(
                row.clone(),
                method,
            ));
        let task = app.apply_ifc_reference_method(row);
        app.drive_headless_task(task).unwrap();
    }
    fn tag(doc: &Document) -> Vec<document::xdata::XDataValue> {
        doc.entities()
            .find_map(|e| match e {
                EntityType::Insert(i) if i.block_name == "IFC" => Some(
                    i.common
                        .extended_data
                        .get_record("OPENAEC_IFC_XREF")
                        .unwrap()
                        .values
                        .clone(),
                ),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn actual_ifc_upgrade_keep_accept_undo_redo_restore_profile_handles_and_packet_together() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, h) = setup();
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        // Optional synthetic fixture for the actual WASM keep/accept flow.
        // Export the same frozen-v2 host and unsupported nearest association
        // exercised below, through the real save boundary. No user model.
        if let Some(directory) = std::env::var_os("OCS_IFC_BROWSER_FIXTURE_DIR") {
            let directory = std::path::PathBuf::from(directory);
            assert!(directory.is_absolute());
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join("building.ifc"), ifc_plan::TWO_WALLS_FIXTURE).unwrap();
            let mut saved = before.clone();
            // Make the technical legacy fixture readable in the desktop app.
            // Keep the same frozen profile and unsupported nearest association.
            let mut style = document::tables::DimStyle::new("IFC-Proef");
            style.dimtxt = 130.;
            style.dimasz = 80.;
            style.dimexo = 80.;
            style.dimexe = 60.;
            style.dimgap = 60.;
            style.dimlfac = 0.001;
            style.dimdec = 2;
            style.dimpost = "<> m".into();
            saved.dim_styles.add(style).unwrap();
            for handle in saved
                .entities()
                .filter(|e| matches!(e, EntityType::Dimension(_)))
                .map(|e| e.common().handle)
                .collect::<Vec<_>>()
            {
                let Some(EntityType::Dimension(d)) = saved.get_entity_mut(handle) else {
                    unreachable!()
                };
                let document::entities::Dimension::Linear(d) = d.as_mut() else {
                    unreachable!()
                };
                d.second_point = Vector3::ZERO;
                d.definition_point = Vector3::new(3000., 3200., 0.);
                d.base.definition_point = d.definition_point;
                d.base.text_middle_point = Vector3::ZERO;
                d.base.text_user_positioned = false;
                d.base.style_name = "IFC-Proef".into();
                d.base.actual_measurement = d.measurement();
                crate::entities::dimension::set_dimension_text_override(
                    &mut d.base,
                    Some("Overstap: <>".into()),
                );
            }
            ifc_slice::ensure_app(&mut saved);
            saved.block_records.get_mut("IFC").unwrap().xref_path = "building.ifc".into();
            xref::strip_resolved_xref_content(&mut saved);
            for (extension, format) in [
                ("dwg", &document::Dwg as &dyn document::Format),
                ("dxf", &document::Dxf as &dyn document::Format),
            ] {
                let (bytes, loss) = format.write(&saved).unwrap();
                assert!(loss.is_empty(), "{loss:?}");
                let (fresh, loss) = format.read(&bytes).unwrap();
                assert!(loss.is_empty(), "{loss:?}");
                assert_eq!(
                    tag(&fresh)[0],
                    document::xdata::XDataValue::String("v2".into())
                );
                std::fs::write(directory.join(format!("legacy-v2.{extension}")), bytes).unwrap();
            }
        }
        let oldtag = tag(&before);
        let oldkeys = ifc_slice::source_keys(&before, h).unwrap();
        let undo = app.tabs[i].history.undo_stack.len();
        offer(&mut app, dir.path(), h);
        // Closing the overview without Apply makes no change.
        assert_eq!(app.tabs[i].scene.session.document, before);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
        offer(&mut app, dir.path(), h);
        apply_method(
            &mut app,
            crate::ui::window::ifc_xref_details::DrawingMethod::Current,
        );
        app.finish_pending_history(i);
        let accepted =
            ifc_slice::continuity::storage::read_snapshot(&app.tabs[i].scene.session.document, h)
                .unwrap()
                .unwrap();
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo + 1);
        assert_ne!(tag(&app.tabs[i].scene.session.document), oldtag);
        assert_eq!(
            ifc_slice::unresolved(&app.tabs[i].scene.session.document, None, Some(h)),
            1
        );
        app.undo_steps(1);
        assert_eq!(tag(&app.tabs[i].scene.session.document), oldtag);
        assert_eq!(
            ifc_slice::source_keys(&app.tabs[i].scene.session.document, h).unwrap(),
            oldkeys
        );
        assert!(ifc_slice::continuity::storage::read_snapshot(
            &app.tabs[i].scene.session.document,
            h
        )
        .unwrap()
        .is_none());
        app.redo_steps(1);
        let restored =
            ifc_slice::continuity::storage::read_snapshot(&app.tabs[i].scene.session.document, h)
                .unwrap()
                .unwrap();
        assert_eq!(restored.source_handles, accepted.source_handles);
        assert_eq!(restored.issued_handles, accepted.issued_handles);
    }

    #[test]
    fn actual_ifc_overview_rejects_an_obsolete_target_without_an_undo_step() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, h) = setup();
        let i = app.active_tab;
        offer(&mut app, dir.path(), h);
        let undo = app.tabs[i].history.undo_stack.len();
        let doc = &mut app.tabs[i].scene.session.document;
        let insert = doc
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(i) if i.block_name == "IFC" => Some(i.common.handle),
                _ => None,
            })
            .unwrap();
        let EntityType::Insert(insert) = doc.get_entity_mut(insert).unwrap() else {
            panic!()
        };
        insert.insert_point.x += 100.;
        let before = doc.clone();
        apply_method(
            &mut app,
            crate::ui::window::ifc_xref_details::DrawingMethod::Current,
        );
        assert_eq!(app.tabs[i].scene.session.document, before);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
        assert!(app
            .xref_ui
            .xref_manager
            .ifc_details
            .as_ref()
            .unwrap()
            .error
            .is_some());
    }
    #[test]
    fn actual_ifc_overview_can_choose_current_after_applying_legacy_without_manual_source_check() {
        use crate::ui::window::{ifc_xref_details::DrawingMethod, xref_manager::XrefMsg};
        use ifc_slice::reload_policy::{choice, Choice};
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, block) = setup();
        let i = app.active_tab;
        offer(&mut app, dir.path(), block);
        apply_method(&mut app, DrawingMethod::Legacy);
        app.finish_pending_history(i);
        assert_eq!(
            choice(&app.tabs[i].scene.session.document, block).unwrap(),
            Some(Choice::Legacy)
        );
        assert!(app.xref_ui.ifc_method_review.is_none());
        let before = app.tabs[i].scene.session.document.clone();
        let row = review_row(&mut app);
        let task = app.update(Message::Xref(XrefMsg::IfcMethodChoice(
            row.clone(),
            DrawingMethod::Current,
        )));
        app.drive_headless_task(task).unwrap();
        let state = app.xref_ui.xref_manager.ifc_details.as_ref().unwrap();
        assert_eq!(state.selected, Some(DrawingMethod::Current));
        assert!(!state.loading);
        assert!(
            state.current_available,
            "changing the method must prepare a new guarded candidate automatically"
        );
        assert!(app.xref_ui.ifc_method_review.is_some());
        assert_eq!(
            app.tabs[i].scene.session.document, before,
            "choosing alone must not migrate"
        );
        let task = app.update(Message::Xref(XrefMsg::IfcApplyMethod(row)));
        assert!(app.xref_ui.xref_manager.ifc_details.as_ref().unwrap().applying);
        app.drive_headless_task(task).unwrap();
        assert!(app.ifc_work.is_none());
        assert_eq!(
            choice(&app.tabs[i].scene.session.document, block).unwrap(),
            Some(Choice::Current)
        );
    }

    #[test]
    fn ifc_reload_keeps_model_view_changed_while_worker_runs() {
        use crate::ui::window::xref_manager::{XrefMsg, XrefPaletteOp};
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, h) = setup();
        let i = app.active_tab;
        offer(&mut app, dir.path(), h);
        apply_method(&mut app, crate::ui::window::ifc_xref_details::DrawingMethod::Legacy);
        app.tabs[i].scene.sync_camera_to_document();
        app.refresh_xref_manager();
        let row = review_row(&mut app);
        let depth = app.tabs[i].history.undo_stack.len();
        let task = app.update(Message::Xref(XrefMsg::RowOp(row, XrefPaletteOp::Reload)));
        assert!(app.ifc_work.is_some());
        let before = app.tabs[i].scene.session.document.vports.clone();
        app.tabs[i].scene.view_state.camera.borrow_mut().zoom(1.25);
        app.tabs[i].scene.sync_camera_to_document();
        let zoomed = app.tabs[i].scene.session.document.vports.clone();
        assert_ne!(before, zoomed);
        app.drive_headless_task(task).unwrap();
        assert_eq!(app.tabs[i].scene.session.document.vports, zoomed);
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
    }

    #[test]
    fn ifc_reload_uses_tab_bound_bytes_and_rejects_rebinding_during_work() {
        use document::{ifccad::IfccadExternalSourceLocation, Format};
        use std::sync::Arc;
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, _) = setup();
        let i = app.active_tab;
        let (original, _) = document::Dxf
            .read(include_bytes!(
                "../../../tests/fixtures/ifc-xref/saved-v3-xref.dxf"
            ))
            .unwrap();
        let mut native = document::Ifccad.export_ifccad(&original).unwrap().drawing;
        let name = "bound-only.ifc";
        for source in &mut native.external_sources {
            source.location = IfccadExternalSourceLocation::SearchFileName {
                file_name: name.into(),
            };
            source.cad_path_spelling = None;
        }
        let bytes = document::ifccad::encode_ifccad_document(&native).unwrap();
        let (opened, session) = ocs_save::read_ifccad_for_edit(bytes.bytes()).unwrap();
        let session = session.unwrap();
        let mut doc = opened.document;
        let block = doc
            .block_records
            .iter()
            .find(|r| r.xref_path == name)
            .unwrap()
            .handle;
        session.prepare_cad_external_sources(&mut doc).unwrap();
        let bind = |bytes: &[u8]| {
            session
                .bind_external_source_bytes(block, name, name.into(), Arc::new(bytes.to_vec()))
                .unwrap();
        };
        bind(include_bytes!(
            "../../../tests/fixtures/ifc-xref/saved-v3-source.ifc"
        ));
        app.tabs[i].scene.session.document = doc;
        app.tabs[i].current_path = Some(dir.path().join("host.ifccad"));
        app.tabs[i].ifccad_session = Some(session.clone());
        assert!(!dir.path().join(name).exists());
        let reload = |app: &mut OpenCADStudio| {
            app.start_ifc_reload(Some(vec![block.value()]), Vec::new())
                .unwrap()
        };
        let initial_depth = app.tabs[i].history.undo_stack.len();
        let task = reload(&mut app);
        app.drive_headless_task(task).unwrap();
        assert_eq!(app.tabs[i].history.undo_stack.len(), initial_depth + 1);
        let accepted = app.tabs[i].scene.session.document.clone();
        assert!(!ifc_slice::source_keys(&accepted, block).unwrap().is_empty());
        let undo = app.tabs[i].history.undo_stack.len();
        let task = reload(&mut app);
        bind(include_bytes!(
            "../../../tests/fixtures/ifc-xref/wall-moved.ifc"
        ));
        app.drive_headless_task(task).unwrap();
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
        assert_eq!(app.tabs[i].scene.session.document, accepted);
    }

    #[test]
    fn ifc_menu_reload_routes_share_one_job_and_discard_late_results() {
        use crate::ui::window::xref_manager::{XrefMsg, XrefPaletteOp};
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, h) = setup();
        let i = app.active_tab;
        offer(&mut app, dir.path(), h);
        apply_method(&mut app, crate::ui::window::ifc_xref_details::DrawingMethod::Legacy);
        app.refresh_xref_manager();
        let row = review_row(&mut app);
        for event in [
            XrefMsg::ManagerReloadAll,
            XrefMsg::ManagerOp(XrefPaletteOp::Reload),
            XrefMsg::RowOp(row, XrefPaletteOp::Reload),
        ] {
            let depth = app.tabs[i].history.undo_stack.len();
            let task = app.update(Message::Xref(event));
            assert!(app.ifc_work.is_some());
            let duplicate = app.dispatch_command("XRELOAD");
            app.drive_headless_task(duplicate).unwrap();
            assert!(app.ifc_work.is_some());
            app.tabs[i].scene.session.document.header.insertion_units += 1;
            let edited = app.tabs[i].scene.session.document.clone();
            app.drive_headless_task(task).unwrap();
            assert!(app.ifc_work.is_none());
            assert_eq!(app.tabs[i].scene.session.document, edited);
            assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
        }
    }

    #[test]
    fn ifc_attach_rejects_source_changed_since_storey_selection() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, _) = setup();
        let path = dir.path().join("building.ifc");
        let task = app.read_ifc_slice(&path);
        app.drive_headless_task(task).unwrap();
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let depth = app.tabs[i].history.undo_stack.len();
        std::fs::write(&path, b"changed").unwrap();
        let task = app.update_ifc_plan(IfcPlanMsg::Import);
        assert!(app.ifc_work.is_some());
        app.drive_headless_task(task).unwrap();
        let state = app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap();
        assert!(!state.pending && state.error.is_some());
        assert_eq!(app.tabs[i].scene.session.document, before);
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
    }

    #[test]
    fn actual_xreload_requires_overview_choice_and_remembers_legacy() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _dir, h) = setup();
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let undo = app.tabs[i].history.undo_stack.len();
        let task = app.dispatch_command("XRELOAD");
        app.drive_headless_task(task).unwrap();
        assert_ne!(app.active_modal, Some(crate::app::ModalKind::IfcPlan));
        assert_eq!(app.tabs[i].scene.session.document, before);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
        // Closing the overview without Apply makes no change.
        offer(&mut app, _dir.path(), h);
        apply_method(
            &mut app,
            crate::ui::window::ifc_xref_details::DrawingMethod::Legacy,
        );
        let task = app.dispatch_command("XRELOAD");
        app.drive_headless_task(task).unwrap();
        assert!(ifc_slice::continuity::storage::read_snapshot(
            &app.tabs[i].scene.session.document,
            h
        )
        .unwrap()
        .is_none());
        assert_eq!(
            tag(&app.tabs[i].scene.session.document)[0],
            document::xdata::XDataValue::String("v2".into())
        );
        assert_eq!(
            ifc_slice::unresolved(&app.tabs[i].scene.session.document, None, Some(h)),
            0
        );
    }
    #[test]
    fn ifc_upgrade_keep_preserves_unloaded_flags_and_targeted_reload_offers_review() {
        let _lock = crate::headless_ui_lock();
        for command in ["XRELOAD", "XREF Reload IFC"] {
            let (mut app, _dir, h) = setup();
            let i = app.active_tab;
            crate::io::xref::unload_reference(&mut app.tabs[i].scene.session.document, h.value())
                .unwrap();
            app.tabs[i].xref_unloaded.add(h.value());
            app.tabs[i]
                .xref_stat_cache
                .insert(h.value(), std::time::UNIX_EPOCH);
            app.finish_pending_history(i);
            let before = app.tabs[i].scene.session.document.clone();
            let flags = app.tabs[i].xref_unloaded.clone();
            let stamps = app.tabs[i].xref_stat_cache.clone();
            let depth = app.tabs[i].history.undo_stack.len();
            let task = app.dispatch_command(command);
            app.drive_headless_task(task).unwrap();
            assert_eq!(app.active_modal, None, "{command}");
            // Closing the overview without Apply makes no change.
            app.finish_pending_history(i);
            assert_eq!(app.tabs[i].scene.session.document, before);
            assert_eq!(app.tabs[i].xref_unloaded.as_set(), flags.as_set());
            assert_eq!(app.tabs[i].xref_stat_cache.0, stamps.0);
            assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
        }
    }

    #[test]
    fn ifc_upgrade_palette_keep_preserves_other_underlay_reload_undo() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _dir, h) = setup();
        let i = app.active_tab;
        crate::io::xref::unload_reference(&mut app.tabs[i].scene.session.document, h.value())
            .unwrap();
        app.tabs[i].xref_unloaded.add(h.value());
        let doc = &mut app.tabs[i].scene.session.document;
        let pdf = doc.allocate_handle();
        let mut definition = document::objects::UnderlayDefinition::pdf("missing.pdf", "1");
        definition.handle = pdf;
        definition.unloaded = true;
        doc.objects
            .insert(pdf, ObjectType::UnderlayDefinition(definition));
        app.refresh_xref_manager();
        let selected = app
            .xref_ui
            .xref_manager
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.key == h.value() || e.key == pdf.value())
            .map(|(i, _)| i)
            .collect();
        app.xref_ui.xref_manager.selected = selected;
        app.finish_pending_history(i);
        let depth = app.tabs[i].history.undo_stack.len();
        use crate::ui::window::xref_manager::{XrefMsg, XrefPaletteOp};
        let task = app.update(Message::Xref(XrefMsg::ManagerOp(XrefPaletteOp::Reload)));
        assert!(app.ifc_work.is_some());
        app.drive_headless_task(task).unwrap();
        assert!(app.ifc_work.is_none());
        assert_ne!(app.active_modal, Some(crate::app::ModalKind::IfcPlan));
        // Closing the overview without Apply makes no change.
        app.finish_pending_history(i);
        assert!(app.tabs[i].xref_unloaded.is_unloaded(h.value()));
        let ObjectType::UnderlayDefinition(definition) = app.tabs[i]
            .scene
            .session
            .document
            .objects
            .get(&pdf)
            .unwrap()
        else {
            panic!()
        };
        assert!(!definition.unloaded);
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
        app.undo_steps(1);
        let ObjectType::UnderlayDefinition(definition) = app.tabs[i]
            .scene
            .session
            .document
            .objects
            .get(&pdf)
            .unwrap()
        else {
            panic!()
        };
        assert!(definition.unloaded);
    }

    #[test]
    fn ifc_actual_placement_rejects_damaged_packet_dictionary_atomically() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, _) = setup();
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let root = doc.header.named_objects_dict_handle;
        let ObjectType::Dictionary(dictionary) = doc.objects.get_mut(&root).unwrap() else {
            panic!()
        };
        dictionary.entries.push((
            crate::io::xref::ifc_slice::continuity::storage::DICTIONARY_NAME.into(),
            Handle::new(u64::MAX),
        ));
        app.finish_pending_history(i);
        let before = app.tabs[i].scene.session.document.clone();
        let depth = app.tabs[i].history.undo_stack.len();
        let dirty = app.tabs[i].dirty;
        let model = ifc_plan::load_model(ifc_plan::TWO_WALLS_FIXTURE).unwrap();
        let view = ifc_slice::tracked_view(&model, 0, 1.2, 1.5).unwrap();
        let path = dir.path().join("building.ifc");
        let ready = ifc_slice::from_model(&model, &path, &view).unwrap();
        app.place_ifc_slice(i, &path, &view, ready);
        app.finish_pending_history(i);
        assert_eq!(app.tabs[i].scene.session.document, before);
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
        assert_eq!(app.tabs[i].dirty, dirty);
    }
    #[test]
    fn ifc_failed_reload_keeps_accepted_unloaded_flags_and_cache() {
        let _lock = crate::headless_ui_lock();
        for command in ["XRELOAD", "XREF Reload IFC"] {
            for missing in [false, true] {
                let (mut app, dir, h) = setup();
                let i = app.active_tab;
                crate::io::xref::unload_reference(
                    &mut app.tabs[i].scene.session.document,
                    h.value(),
                )
                .unwrap();
                app.post_ref_op(i);
                app.tabs[i].xref_unloaded.add(h.value());
                app.tabs[i]
                    .xref_stat_cache
                    .insert(h.value(), std::time::UNIX_EPOCH);
                app.finish_pending_history(i);
                let flags = app.tabs[i].xref_unloaded.as_set().clone();
                let stamps = app.tabs[i].xref_stat_cache.0.clone();
                if missing {
                    std::fs::remove_file(dir.path().join("building.ifc")).unwrap();
                } else {
                    std::fs::write(dir.path().join("building.ifc"), "invalid IFC").unwrap();
                }
                let task = app.dispatch_command(command);
                app.drive_headless_task(task).unwrap();
                app.finish_pending_history(i);
                assert_eq!(
                    app.tabs[i].xref_unloaded.as_set(),
                    &flags,
                    "{command}, missing={missing}: failed IFC reload must retain accepted flags"
                );
                assert_eq!(
                    app.tabs[i].xref_stat_cache.0, stamps,
                    "failed IFC projection is not a new source baseline"
                );
            }
        }
    }
    fn add_follow_dimension(
        app: &mut OpenCADStudio,
        block: Handle,
        midpoint: bool,
        two_anchors: bool,
    ) -> (Handle, Handle, Vector3, Vector3) {
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let copy_for = |moving: bool| {
            ifc_slice::source_keys(doc,block).unwrap().keys().copied().find(|h| {
            matches!(doc.get_entity(*h),Some(EntityType::Line(l)) if l.start.y>1900. && l.end.y>1900. && (l.start.x>5000.)==moving)
        }).unwrap()
        };
        let moving = copy_for(true);
        let fixed = copy_for(false);
        let EntityType::Line(line) = doc.get_entity(moving).unwrap() else {
            panic!()
        };
        let first = if midpoint {
            (line.start + line.end) * 0.5
        } else {
            line.start
        };
        let EntityType::Line(line) = doc.get_entity(fixed).unwrap() else {
            panic!()
        };
        let second = if two_anchors {
            line.start
        } else {
            Vector3::ZERO
        };
        let insert = doc
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(i) if i.block_name == "IFC" => Some(i.common.handle),
                _ => None,
            })
            .unwrap();
        let EntityType::Insert(reference) = doc.get_entity(insert).unwrap() else {
            panic!()
        };
        let (s, c) = reference.rotation.sin_cos();
        let world = |p: Vector3| {
            reference.insert_point + Vector3::new(c * p.x - s * p.y, s * p.x + c * p.y, 0.)
        };
        let first = world(first);
        let second = if two_anchors { world(second) } else { second };
        let dimension = doc
            .add_entity(EntityType::Dimension(Box::new(
                document::entities::Dimension::Linear(
                    document::entities::DimensionLinear::horizontal(first, second),
                ),
            )))
            .unwrap();
        let reference = |copy, point, midpoint| AssocDimensionReference {
            class_name: "AcDbOsnapPointRef".into(),
            osnap_type: if midpoint { 2 } else { 1 },
            xrefs: vec![insert, copy],
            main_subent_type: 1,
            main_gs_marker: 0,
            osnap_distance: if midpoint { 0.5 } else { 0. },
            osnap_point: point,
            ..Default::default()
        };
        let handle = doc.allocate_handle();
        let mut object = AssociativeObject::new("DIMASSOC", "AcDbDimAssoc");
        object.handle = handle;
        object.data = AssociativeData::DimensionAssociation(AssocDimensionAssociation {
            dimension,
            associativity: if two_anchors { 3 } else { 1 },
            references: [
                vec![reference(moving, first, midpoint)],
                if two_anchors {
                    vec![reference(fixed, second, false)]
                } else {
                    vec![]
                },
                vec![],
                vec![],
            ],
            ..Default::default()
        });
        doc.objects.insert(handle, ObjectType::Associative(object));
        app.post_ref_op(i);
        (dimension, handle, first, second)
    }
    fn dimension_points(app: &OpenCADStudio, dimension: Handle) -> (Vector3, Vector3) {
        let EntityType::Dimension(d) = app.tabs[app.active_tab]
            .scene
            .session
            .document
            .get_entity(dimension)
            .unwrap()
        else {
            panic!()
        };
        let document::entities::Dimension::Linear(d) = d.as_ref() else {
            panic!()
        };
        (d.first_point, d.second_point)
    }

    #[test]
    #[ignore = "requires the local SampleHouse reload fixtures produced by ocs_io"]
    fn actual_ifc_samplehouse_reload_moves_only_verified_dimensions() {
        use document::Format;

        let _lock = crate::headless_ui_lock();
        let root = std::path::PathBuf::from(
            std::env::var_os("OCS_SAMPLEHOUSE_REPORT_DIR").expect("SampleHouse fixture directory"),
        );
        for name in [
            "desk-200-mm",
            "coffee-table-250-mm",
            "desk-replaced-same-location",
            "mullion-125-mm",
        ] {
            let source = root.join(name);
            let dir = tempfile::tempdir().unwrap();
            let ifc = dir.path().join("Ifc4_SampleHouse.ifc");
            std::fs::copy(source.join("Ifc4_SampleHouse.ifc"), &ifc).unwrap();
            let (mut doc, _) = document::Dxf
                .read(&std::fs::read(source.join("before.dxf")).unwrap())
                .unwrap();
            let infos = xref::resolve_xrefs(&mut doc, dir.path());
            assert_eq!(
                infos[0].status,
                xref::XrefStatus::Loaded,
                "{name}: {infos:?}"
            );
            let block = doc.block_records.get("IFC").unwrap().handle;
            let mut dimensions = doc
                .entities()
                .filter_map(|e| matches!(e, EntityType::Dimension(_)).then_some(e.common().handle))
                .collect::<Vec<_>>();
            dimensions.sort();
            assert_eq!(dimensions.len(), 2);
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.automation_op(r#"{"op":"new"}"#);
            let i = app.active_tab;
            app.tabs[i].current_path = Some(dir.path().join("before.dxf"));
            app.tabs[i].scene.session.document = doc;
            app.post_ref_op(i);
            let read_points = |app: &OpenCADStudio| {
                dimensions
                    .iter()
                    .map(|h| dimension_points(app, *h))
                    .collect::<Vec<_>>()
            };
            let old = read_points(&app);
            assert!(ifc_slice::unresolved_dimensions(
                &app.tabs[i].scene.session.document,
                Some(block),
            )
            .is_empty());
            std::fs::copy(source.join("revision.ifc"), &ifc).unwrap();
            let task = app.dispatch_command("XRELOAD");
            app.drive_headless_task(task).unwrap();
            app.finish_pending_history(i);
            let new = read_points(&app);
            assert_eq!(new[0], old[0], "{name}: stationary dimension");
            let unresolved =
                ifc_slice::unresolved_dimensions(&app.tabs[i].scene.session.document, Some(block));
            let shift = match name {
                "desk-200-mm" => Some(200.),
                "coffee-table-250-mm" => Some(250.),
                "mullion-125-mm" => Some(125.),
                _ => None,
            };
            if let Some(shift) = shift {
                assert!(unresolved.is_empty());
                assert!((new[1].0.x - old[1].0.x - shift).abs() < 0.01);
                assert!((new[1].0.y - old[1].0.y).abs() < 0.01);
            } else {
                assert_eq!(unresolved, vec![dimensions[1]], "{name}");
                assert_eq!(new[1], old[1], "{name}: last displayed measure remains");
            }
            app.undo_steps(1);
            assert_eq!(read_points(&app), old, "{name}: undo");
            assert!(
                ifc_slice::unresolved_dimensions(&app.tabs[i].scene.session.document, Some(block),)
                    .is_empty(),
                "{name}: undo restored the two links"
            );
        }
    }

    #[test]
    fn actual_ifc_rotated_insert_follows_model_displacement_in_drawing_coordinates() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, block) = setup();
        offer(&mut app, dir.path(), block);
        apply_method(&mut app, crate::ui::window::ifc_xref_details::DrawingMethod::Current);
        let doc = &mut app.tabs[app.active_tab].scene.session.document;
        let h = doc.entities().find_map(|e| match e {
            EntityType::Insert(i) if i.block_name == "IFC" => Some(i.common.handle),
            _ => None,
        }).unwrap();
        let EntityType::Insert(insert) = doc.get_entity_mut(h).unwrap() else { panic!() };
        let radians = 43_f64.to_radians();
        insert.rotation = radians;
        insert.insert_point = Vector3::new(12000., -2000., 0.);
        let (dim, _, first, second) = add_follow_dimension(&mut app, block, true, true);
        let source = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
            .unwrap().replace("(6.,0.,0.)", "(7.,0.,0.)");
        std::fs::write(dir.path().join("building.ifc"), source).unwrap();
        let task = app.dispatch_command("XRELOAD");
        app.drive_headless_task(task).unwrap();
        let (after, fixed) = dimension_points(&app, dim);
        assert!((after.x - first.x - 1000. * radians.cos()).abs() < 0.01);
        assert!((after.y - first.y - 1000. * radians.sin()).abs() < 0.01);
        assert!((fixed.x - second.x).abs() < 0.01 && (fixed.y - second.y).abs() < 0.01);
        assert_eq!(ifc_slice::unresolved(
            &app.tabs[app.active_tab].scene.session.document, Some(dim), Some(block)
        ), 0);
    }

    #[test]
    fn actual_ifc_reload_updates_end_mid_dimension_geometry_after_translation_and_extension() {
        let _lock = crate::headless_ui_lock();
        for midpoint in [false, true] {
            for (needle, replacement, dx, dy) in [
                ("(6.,0.,0.)", "(7.,0.,0.)", 1000., 0.),
                ("#21,0.2,4.)", "#21,0.2,4.5)", 0., 250.),
            ] {
                let (mut app, dir, block) = setup();
                offer(&mut app, dir.path(), block);
                apply_method(
                    &mut app,
                    crate::ui::window::ifc_xref_details::DrawingMethod::Current,
                );
                let (dimension, _, first, second) =
                    add_follow_dimension(&mut app, block, midpoint, false);
                let source = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
                    .unwrap()
                    .replace(needle, replacement);
                std::fs::write(dir.path().join("building.ifc"), source).unwrap();
                let task = app.dispatch_command("XRELOAD");
                app.drive_headless_task(task).unwrap();
                let (new_first, new_second) = dimension_points(&app, dimension);
                assert!(
                    (new_first.x - first.x - dx).abs() < 0.01,
                    "{new_first:?} vs {first:?}"
                );
                assert!(
                    (new_first.y - first.y - dy).abs() < 0.01,
                    "{new_first:?} vs {first:?}"
                );
                assert_eq!(new_second, second);
                assert_eq!(
                    ifc_slice::unresolved(
                        &app.tabs[app.active_tab].scene.session.document,
                        Some(dimension),
                        Some(block)
                    ),
                    0
                );
            }
        }
    }
    #[test]
    fn actual_ifc_dimension_text_follows_source_edits_and_moved_insert() {
        let _lock = crate::headless_ui_lock();
        fn text_position(
            app: &OpenCADStudio,
            handle: Handle,
            style: &document::tables::DimStyle,
        ) -> Vector3 {
            let doc = &app.tabs[app.active_tab].scene.session.document;
            let Some(EntityType::Dimension(d)) = doc.get_entity(handle) else {
                panic!("dimension")
            };
            crate::entities::dimension::dimension_text_pos_f64(d, Some(style), 130., 1., Some(doc))
        }
        for manual in [false, true] {
            for operation in [
                "source-translation",
                "source-extension",
                "insert-translation",
            ] {
                let (mut app, dir, block) = setup();
                offer(&mut app, dir.path(), block);
                apply_method(
                    &mut app,
                    crate::ui::window::ifc_xref_details::DrawingMethod::Current,
                );
                let i = app.active_tab;
                let (dimension, _, _, _) = add_follow_dimension(&mut app, block, false, true);
                let mut style = document::tables::DimStyle::new("Text-follow-test");
                style.dimtxt = 130.;
                style.dimasz = 80.;
                let Some(EntityType::Dimension(d)) =
                    app.tabs[i].scene.session.document.get_entity_mut(dimension)
                else {
                    panic!("dimension")
                };
                let document::entities::Dimension::Linear(d) = d.as_mut() else {
                    panic!("linear")
                };
                d.definition_point = Vector3::new(3000., 3600., 0.);
                d.base.definition_point = d.definition_point;
                d.base.text_middle_point = Vector3::ZERO;
                let automatic = text_position(&app, dimension, &style);
                let cached = automatic
                    + if manual {
                        Vector3::new(700., 300., 0.)
                    } else {
                        Vector3::ZERO
                    };
                let Some(EntityType::Dimension(d)) =
                    app.tabs[i].scene.session.document.get_entity_mut(dimension)
                else {
                    panic!("dimension")
                };
                d.base_mut().text_user_positioned = manual;
                d.base_mut().text_middle_point = cached;
                d.base_mut().insertion_point = cached;
                app.post_ref_op(i);
                assert_eq!(
                    text_position(&app, dimension, &style),
                    cached,
                    "a no-op retains the saved appearance"
                );
                let carry = match operation {
                    "source-translation" => {
                        let source = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
                            .unwrap()
                            .replace("(6.,0.,0.)", "(7.,0.,0.)");
                        std::fs::write(dir.path().join("building.ifc"), source).unwrap();
                        let task = app.dispatch_command("XRELOAD");
                        app.drive_headless_task(task).unwrap();
                        Vector3::new(500., 0., 0.)
                    }
                    "source-extension" => {
                        let source = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
                            .unwrap()
                            .replace("#21,0.2,4.)", "#21,0.2,4.5)");
                        std::fs::write(dir.path().join("building.ifc"), source).unwrap();
                        let task = app.dispatch_command("XRELOAD");
                        app.drive_headless_task(task).unwrap();
                        Vector3::new(0., 250., 0.)
                    }
                    _ => {
                        let insert = app.tabs[i]
                            .scene
                            .session
                            .document
                            .entities()
                            .find_map(|e| match e {
                                EntityType::Insert(v) if v.block_name == "IFC" => {
                                    Some(v.common.handle)
                                }
                                _ => None,
                            })
                            .unwrap();
                        app.tabs[i].scene.transform_entities(
                            &[insert],
                            &crate::entities::transform::EntityTransform::Translate(
                                glam::DVec3::new(1200., 400., 0.),
                            ),
                        );
                        Vector3::new(1200., 400., 0.)
                    }
                };
                let shown = text_position(&app, dimension, &style);
                assert!(
                    (shown - (cached + carry)).length_squared() < 0.0001,
                    "{operation}, manual={manual}: shown {shown:?}, expected {:?}",
                    cached + carry
                );
                let Some(EntityType::Dimension(d)) =
                    app.tabs[i].scene.session.document.get_entity(dimension)
                else {
                    panic!("dimension")
                };
                assert_eq!(d.base().text_user_positioned, manual);
                if manual {
                    assert_eq!(d.base().text_middle_point, cached + carry);
                } else {
                    assert_eq!(
                        d.base().text_middle_point,
                        Vector3::ZERO,
                        "changed automatic placement must be laid out again"
                    );
                }
            }
        }
    }

    #[test]
    fn actual_ifc_reassociation_example_preserves_replaced_object_uncertainty_through_save() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, block) = setup();
        let i = app.active_tab;
        offer(&mut app, dir.path(), block);
        apply_method(
            &mut app,
            crate::ui::window::ifc_xref_details::DrawingMethod::Current,
        );
        // Remove the setup's deliberately unsupported nearest-snap dimension.
        // This fixture starts with exactly two fully resolved END dimensions.
        let old_dimensions: std::collections::HashSet<_> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter(|e| matches!(e, EntityType::Dimension(_)))
            .map(|e| e.common().handle)
            .collect();
        for handle in &old_dimensions {
            app.tabs[i].scene.session.document.remove_entity(*handle);
        }
        app.tabs[i].scene.session.document.objects.retain(|_, o| !matches!(o,
            ObjectType::Associative(a) if matches!(&a.data, AssociativeData::DimensionAssociation(d) if old_dimensions.contains(&d.dimension))));
        let (safe, _, safe_first, safe_second) =
            add_follow_dimension(&mut app, block, false, false);
        let (uncertain, _, old_first, old_second) =
            add_follow_dimension(&mut app, block, false, true);
        let doc = &mut app.tabs[i].scene.session.document;
        let mut style = document::tables::DimStyle::new("IFC-Proef");
        style.dimtxt = 130.;
        style.dimasz = 80.;
        style.dimexo = 80.;
        style.dimexe = 60.;
        style.dimgap = 60.;
        style.dimlfac = 0.001;
        style.dimdec = 2;
        style.dimpost = "<> m".into();
        doc.dim_styles.add(style).unwrap();
        for (handle, y, label) in [(safe, 3600., "A: <>"), (uncertain, 2800., "B: <>")] {
            let Some(EntityType::Dimension(d)) = doc.get_entity_mut(handle) else {
                panic!("dimension")
            };
            let document::entities::Dimension::Linear(d) = d.as_mut() else {
                panic!("linear")
            };
            d.definition_point = Vector3::new(3000., y, 0.);
            d.base.definition_point = d.definition_point;
            d.base.text_middle_point = Vector3::new(3000., y + 100., 0.);
            d.base.style_name = "IFC-Proef".into();
            d.base.user_text = Some(label.into());
        }
        app.post_ref_op(i);
        assert!(
            ifc_slice::unresolved_dimensions(&app.tabs[i].scene.session.document, Some(block))
                .is_empty()
        );
        let original = ifc_plan::TWO_WALLS_FIXTURE;
        let moved = std::str::from_utf8(original)
            .unwrap()
            .replace("(6.,0.,0.)", "(7.,0.,0.)");
        let changed = moved.replace("'0000000000000000000006'", "'0000000000000000000009'");
        assert_ne!(
            changed, moved,
            "left wall gets a genuinely new IFC identity"
        );
        let mut baseline = app.tabs[i]
            .scene
            .document_for_save_with(xref::strip_resolved_xref_content);
        baseline.block_records.get_mut("IFC").unwrap().xref_path = "building.ifc".into();
        let mut files: Vec<(String, Vec<u8>)> = vec![];
        for (extension, format) in [
            ("dwg", &document::Dwg as &dyn document::Format),
            ("dxf", &document::Dxf as &dyn document::Format),
        ] {
            let (bytes, loss) = format.write(&baseline).unwrap();
            assert!(loss.is_empty(), "baseline {extension}: {loss:?}");
            let (mut reopened, loss) = format.read(&bytes).unwrap();
            assert!(loss.is_empty(), "reopen {extension}: {loss:?}");
            // A portable relative source must rebind the saved END anchors
            // before any model change; otherwise this is not a useful fixture.
            let (infos, upgrades) = xref::resolve_xrefs_for_keys_with_ifc_upgrades(
                &mut reopened,
                dir.path(),
                &[block].into_iter().collect(),
                None,
            );
            assert!(upgrades.is_empty());
            assert_eq!(infos[0].status, xref::XrefStatus::Loaded);
            assert!(
                ifc_slice::unresolved_dimensions(&reopened, Some(block)).is_empty(),
                "baseline {extension} associations"
            );
            files.push((format!("01-start/maatkoppelingen-start.{extension}"), bytes));
        }
        std::fs::write(dir.path().join("building.ifc"), &changed).unwrap();
        let task = app.dispatch_command("XRELOAD");
        app.drive_headless_task(task).unwrap();
        let (new_first, new_second) = dimension_points(&app, safe);
        assert!((new_first.x - safe_first.x - 1000.).abs() < 0.01);
        assert_eq!(new_second, safe_second);
        assert_eq!(
            dimension_points(&app, uncertain),
            (old_first, old_second),
            "uncertain dimension stays at its last accepted points"
        );
        assert_eq!(
            ifc_slice::unresolved_dimensions(&app.tabs[i].scene.session.document, Some(block)),
            vec![uncertain]
        );
        assert_eq!(
            ifc_slice::unresolved(
                &app.tabs[i].scene.session.document,
                Some(uncertain),
                Some(block)
            ),
            1
        );
        let mut after = app.tabs[i]
            .scene
            .document_for_save_with(xref::strip_resolved_xref_content);
        after.block_records.get_mut("IFC").unwrap().xref_path = "building.ifc".into();
        for (extension, format) in [
            ("dwg", &document::Dwg as &dyn document::Format),
            ("dxf", &document::Dxf as &dyn document::Format),
        ] {
            let (bytes, loss) = format.write(&after).unwrap();
            assert!(loss.is_empty(), "after {extension}: {loss:?}");
            let (mut reopened, loss) = format.read(&bytes).unwrap();
            assert!(loss.is_empty());
            let (infos, upgrades) = xref::resolve_xrefs_for_keys_with_ifc_upgrades(
                &mut reopened,
                dir.path(),
                &[block].into_iter().collect(),
                None,
            );
            assert!(upgrades.is_empty());
            assert_eq!(infos[0].status, xref::XrefStatus::Loaded);
            assert_eq!(
                ifc_slice::unresolved_dimensions(&reopened, Some(block)),
                vec![uncertain],
                "after {extension}: do not resurrect an uncertain association"
            );
            files.push((
                format!("02-na-herladen/maatkoppelingen-controleren.{extension}"),
                bytes,
            ));
        }
        app.finish_pending_history(i); // finish XRELOAD before starting the next command
        app.refresh_xref_manager();
        let row = review_row(&mut app);
        let _ = app.show_ifc_affected_dimensions(row.clone(), false);
        assert!(app.tabs[i]
            .scene
            .session
            .selection_set
            .selected
            .contains(&uncertain));
        assert!(!app.tabs[i]
            .scene
            .session
            .selection_set
            .selected
            .contains(&safe));
        let _ = app.show_ifc_affected_dimensions(row, true);
        assert_eq!(
            app.tabs[i].active_cmd.as_ref().map(|c| c.name()),
            Some("DIMREASSOCIATE")
        );
        // A visible END snap on an XREF must also complete the repair,
        // not merely start DIMREASSOCIATE. Preserve the other unresolved slot
        // until the person explicitly picks its replacement.
        use crate::scene::viewport_ref::{AcceptedSnap, SnapSourceRef};
        let insert = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(v) if v.block_name == "IFC" => Some(v.common.handle),
                _ => None,
            })
            .unwrap();
        let before_repair_points = dimension_points(&app, uncertain);
        let before_repair_association = app.tabs[i]
            .scene
            .session
            .dimension_association(uncertain)
            .cloned();
        let undo_before_repair = app.tabs[i].history.undo_stack.len();
        let other_reference = app.tabs[i]
            .scene
            .session
            .dimension_association(uncertain)
            .unwrap()
            .references[1]
            .clone();
        let targets = [safe_first + Vector3::new(1000., 0., 0.), old_second];
        for (index, at) in targets.into_iter().enumerate() {
            let source = ifc_slice::source_keys(&app.tabs[i].scene.session.document, block).unwrap().keys().copied().find(|h| {
                matches!(app.tabs[i].scene.session.document.get_entity(*h), Some(EntityType::Line(l))
                    if (l.start.y-l.end.y).abs()<0.01 && ((l.start-at).length_squared()<0.01 || (l.end-at).length_squared()<0.01))
            }).unwrap();
            let at = glam::DVec3::new(at.x, at.y, at.z);
            let accepted = AcceptedSnap {
                paper_point: at,
                model_point: at,
                viewport: None,
                frame: None,
                source: Some(SnapSourceRef {
                    source: crate::command::DimensionAssociationSource::inferred(source),
                    block_path: vec![insert],
                    snap_type: crate::snap::SnapType::Endpoint,
                    intersection: None,
                }),
            };
            if index == 0 {
                let unchanged = app.tabs[i].scene.session.document.clone();
                let mut missing_path = accepted.clone();
                missing_path.source.as_mut().unwrap().block_path.clear();
                assert!(!app.tabs[i].scene.reassociate_block_dimension_point(
                    uncertain,
                    index,
                    &missing_path
                ));
                let mut wrong_point = accepted.clone();
                wrong_point.paper_point.y += 1.;
                wrong_point.model_point.y += 1.;
                assert!(!app.tabs[i].scene.reassociate_block_dimension_point(
                    uncertain,
                    index,
                    &wrong_point
                ));
                assert_eq!(
                    app.tabs[i].scene.session.document, unchanged,
                    "refused snap must not mutate data"
                );
            }
            app.push_accepted_snap(accepted);
            let result = app.tabs[i].active_cmd.as_mut().unwrap().on_point(at);
            let _ = app.apply_cmd_result(result);
            let Some(EntityType::Dimension(repaired)) =
                app.tabs[i].scene.session.document.get_entity(uncertain)
            else {
                panic!("repaired dimension")
            };
            assert_eq!(
                repaired.base().text_middle_point,
                Vector3::ZERO,
                "manual endpoint repair re-lays automatic text"
            );
            let association = app.tabs[i]
                .scene
                .session
                .dimension_association(uncertain)
                .unwrap();
            assert_eq!(
                association.references[index][0].xrefs,
                vec![insert, source],
                "repair must store the actual accepted XREF chain"
            );
            assert!(
                association.references[index][0].xref_paths.is_empty(),
                "accepted replacement must resolve now"
            );
            if index == 0 {
                assert_eq!(
                    association.references[1], other_reference,
                    "do not erase the still-unresolved second point"
                );
            }
        }
        assert!(app.tabs[i].active_cmd.is_none());
        assert_eq!(dimension_points(&app, uncertain), (targets[0], targets[1]));
        assert!(
            ifc_slice::unresolved_dimensions(&app.tabs[i].scene.session.document, Some(block))
                .is_empty()
        );
        app.finish_pending_history(i);
        let repaired_points = dimension_points(&app, uncertain);
        let repaired_association = app.tabs[i]
            .scene
            .session
            .dimension_association(uncertain)
            .cloned();
        assert_eq!(
            app.tabs[i].history.undo_stack.len(),
            undo_before_repair + 1,
            "both repair picks share one undo"
        );
        app.undo_steps(1);
        assert_eq!(dimension_points(&app, uncertain), before_repair_points);
        assert_eq!(
            app.tabs[i].scene.session.dimension_association(uncertain),
            before_repair_association.as_ref()
        );
        app.redo_steps(1);
        assert_eq!(dimension_points(&app, uncertain), repaired_points);
        assert_eq!(
            app.tabs[i].scene.session.dimension_association(uncertain),
            repaired_association.as_ref()
        );
        let task = app.dispatch_command("XRELOAD");
        app.drive_headless_task(task).unwrap();
        assert!(
            ifc_slice::unresolved_dimensions(&app.tabs[i].scene.session.document, Some(block))
                .is_empty(),
            "repair survives the next regeneration"
        );

        if let Some(output) = std::env::var_os("OCS_IFC_REASSOCIATION_FIXTURE_DIR") {
            let output = std::path::PathBuf::from(output);
            assert!(output.is_absolute());
            assert!(!output.exists(), "fresh fixture directory required");
            files.extend([
                ("01-start/building.ifc".into(), original.to_vec()),
                ("01-start/building-origineel.ifc".into(), original.to_vec()),
                (
                    "01-start/building-alleen-verplaatst.ifc".into(),
                    moved.into_bytes(),
                ),
                (
                    "01-start/building-gewijzigd.ifc".into(),
                    changed.as_bytes().to_vec(),
                ),
                ("02-na-herladen/building.ifc".into(), changed.into_bytes()),
            ]);
            let manifest = serde_json::json!({"purpose":"synthetic IFC reassociation review fixture", "source_commit":env!("OCS_GIT_REV"), "safe_dimension":format!("{:X}",safe.value()), "uncertain_dimension":format!("{:X}",uncertain.value()), "expected_unresolved_dimensions":1, "expected_unresolved_points":1, "safe_movement_mm":1000, "baseline_safe_point":[safe_first.x,safe_first.y], "baseline_uncertain_points":[[old_first.x,old_first.y],[old_second.x,old_second.y]], "changed_left_wall_globalid":"0000000000000000000009"});
            files.push((
                "fixture-manifest.json".into(),
                serde_json::to_vec_pretty(&manifest).unwrap(),
            ));
            for (relative, bytes) in files {
                let path = output.join(relative);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, bytes).unwrap();
            }
        }
    }

    #[test]
    fn actual_ifc_native_reopen_follows_safe_dimensions_when_source_changed_since_save() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, block) = setup();
        offer(&mut app, dir.path(), block);
        apply_method(
            &mut app,
            crate::ui::window::ifc_xref_details::DrawingMethod::Current,
        );
        let i = app.active_tab;
        let (safe, _, safe_first, safe_second) =
            add_follow_dimension(&mut app, block, false, false);
        let (both, _, both_first, both_second) = add_follow_dimension(&mut app, block, false, true);
        app.post_ref_op(i);
        let mut baseline = app.tabs[i]
            .scene
            .document_for_save_with(xref::strip_resolved_xref_content);
        baseline.block_records.get_mut("IFC").unwrap().xref_path = "building.ifc".into();
        let moved = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
            .unwrap()
            .replace("(6.,0.,0.)", "(7.,0.,0.)");
        let replaced = moved.replace("'0000000000000000000006'", "'0000000000000000000009'");
        for (extension, format) in [
            ("dwg", &document::Dwg as &dyn document::Format),
            ("dxf", &document::Dxf as &dyn document::Format),
        ] {
            let (bytes, loss) = format.write(&baseline).unwrap();
            assert!(loss.is_empty());
            let path = dir.path().join(format!("reopen.{extension}"));
            std::fs::write(&path, bytes).unwrap();
            for (source, lost_identity) in [(&moved, false), (&replaced, true)] {
                std::fs::write(dir.path().join("building.ifc"), source).unwrap();
                // The actual native file-opening worker, including XREF merge,
                // derived caches and first geometry. No explicit XRELOAD.
                let progress = std::sync::Arc::new(crate::io::OpenProgressState::new(
                    crate::app::OPEN_PHASE_READING,
                ));
                let (_, _, loaded, caches, _) =
                    *iced::futures::executor::block_on(crate::loader::open_path_with_phase(
                        path.clone(),
                        progress,
                        Some(([0., 0., 0., 1.], [1., 1., 1., 1.])),
                    ))
                    .unwrap();
                assert_eq!(caches.xrefs[0].status, xref::XrefStatus::Loaded);
                assert!(loaded.entities().any(|e| matches!(e, EntityType::Line(l) if l.common.owner_handle == block && l.start.x > 6900.)), "source geometry did move");
                app.tabs[i].scene.session.document = loaded;
                let (first, second) = dimension_points(&app, safe);
                assert!((first.x-safe_first.x-1000.).abs()<0.01, "{extension}: reopened safe dimension must follow moved source: {first:?} vs {safe_first:?}");
                assert_eq!(second, safe_second);
                if lost_identity {
                    assert_eq!(
                        dimension_points(&app, both),
                        (both_first, both_second),
                        "freeze the complete uncertain dimension"
                    );
                    assert!(ifc_slice::unresolved_dimensions(
                        &app.tabs[i].scene.session.document,
                        Some(block)
                    )
                    .contains(&both));
                } else {
                    let (first, second) = dimension_points(&app, both);
                    assert!((first.x - both_first.x - 1000.).abs() < 0.01);
                    assert_eq!(second, both_second);
                    assert_eq!(
                        ifc_slice::unresolved(
                            &app.tabs[i].scene.session.document,
                            Some(both),
                            Some(block)
                        ),
                        0
                    );
                    assert_eq!(
                        ifc_slice::unresolved(
                            &app.tabs[i].scene.session.document,
                            Some(safe),
                            Some(block)
                        ),
                        0
                    );
                }
            }
        }
    }

    #[test]
    fn actual_ifc_partial_binding_loss_freezes_whole_dimension_and_offers_normal_repair() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, block) = setup();
        offer(&mut app, dir.path(), block);
        apply_method(
            &mut app,
            crate::ui::window::ifc_xref_details::DrawingMethod::Current,
        );
        let (dimension, association, first, second) =
            add_follow_dimension(&mut app, block, false, true);
        let source = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
            .unwrap()
            .replace("(6.,0.,0.)", "(7.,0.,0.)")
            .replace("#30,#25,", "#30,$,");
        std::fs::write(dir.path().join("building.ifc"), source).unwrap();
        let task = app.dispatch_command("XRELOAD");
        app.drive_headless_task(task).unwrap();
        assert_eq!(
            dimension_points(&app, dimension),
            (first, second),
            "never display a partially updated measurement"
        );
        let i = app.active_tab;
        let ObjectType::Associative(a) = app.tabs[i]
            .scene
            .session
            .document
            .objects
            .get(&association)
            .unwrap()
        else {
            panic!()
        };
        let AssociativeData::DimensionAssociation(a) = &a.data else {
            panic!()
        };
        assert!(
            a.references[0][0].xref_paths.is_empty(),
            "moving source still resolves"
        );
        assert!(
            !a.references[1][0].xref_paths.is_empty(),
            "lost source remains available for repair"
        );
        app.refresh_xref_manager();
        let row = review_row(&mut app);
        let _ = app.show_ifc_affected_dimensions(row.clone(), false);
        assert!(app.tabs[i]
            .scene
            .session
            .selection_set
            .selected
            .contains(&dimension));
        let _ = app.show_ifc_affected_dimensions(row, true);
        assert_eq!(
            app.tabs[i].active_cmd.as_ref().map(|c| c.name()),
            Some("DIMREASSOCIATE")
        );
    }
    #[test]
    fn actual_ifc_overview_ignores_outdated_async_review_generations() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, block) = setup();
        offer(&mut app, dir.path(), block);
        let row = review_row(&mut app);
        let old = app
            .xref_ui
            .xref_manager
            .ifc_details
            .as_ref()
            .unwrap()
            .generation;
        let review = ifc_slice::method_review::prepare(
            &app.tabs[app.active_tab].scene.session.document,
            block,
            dir.path(),
        )
        .unwrap();
        let _task = app.inspect_ifc_reference(row.clone());
        let i = app.active_tab;
        let _ = app.finish_ifc_reference_review(
            app.tabs[i].id,
            app.tabs[i].document_generation,
            old,
            row,
            Ok(review),
        );
        assert!(app.xref_ui.ifc_method_review.is_none());
        assert!(
            app.xref_ui
                .xref_manager
                .ifc_details
                .as_ref()
                .unwrap()
                .loading
        );
    }
    #[test]
    fn actual_ifc_inspection_loading_state_is_cleared_on_document_replacement() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _, _) = setup();
        app.refresh_xref_manager();
        let row = review_row(&mut app);
        let _task = app.inspect_ifc_reference(row);
        let i = app.active_tab;
        app.tabs[i].document_generation += 1;
        app.refresh_xref_manager();
        assert!(app.xref_ui.xref_manager.ifc_details.is_none());
        assert!(app.xref_ui.ifc_method_review.is_none());
    }

    #[test]
    fn actual_ifc_method_apply_preserves_host_hatch_reference_to_the_xref_insert() {
        use document::entities::{BoundaryEdge, BoundaryPath, Hatch, LineEdge};
        use document::types::Vector2;
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, block) = setup();
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let insert = doc
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(i) if i.block_name == "IFC" => Some(i.common.handle),
                _ => None,
            })
            .unwrap();
        let mut path = BoundaryPath::external();
        let corners = [
            Vector2::new(5900., -2000.),
            Vector2::new(6100., -2000.),
            Vector2::new(6100., 2000.),
            Vector2::new(5900., 2000.),
        ];
        for (start, end) in corners.iter().zip(corners.iter().cycle().skip(1)) {
            path.add_edge(BoundaryEdge::Line(LineEdge {
                start: *start,
                end: *end,
            }));
        }
        path.add_boundary_handle(insert);
        let mut hatch = Hatch::solid();
        hatch.is_associative = true;
        hatch.paths.push(path);
        let hatch = doc.add_entity(EntityType::Hatch(Box::new(hatch))).unwrap();
        offer(&mut app, dir.path(), block);
        apply_method(
            &mut app,
            crate::ui::window::ifc_xref_details::DrawingMethod::Current,
        );
        let task = app.dispatch_command("XRELOAD");
        app.drive_headless_task(task).unwrap();
        let EntityType::Hatch(hatch) = app.tabs[i]
            .scene
            .session
            .document
            .get_entity(hatch)
            .unwrap()
        else {
            panic!()
        };
        assert!(hatch.is_associative);
        assert_eq!(hatch.paths[0].boundary_handles, vec![insert]);
        assert!(matches!(
            app.tabs[i].scene.session.document.get_entity(insert),
            Some(EntityType::Insert(_))
        ));
    }
    #[test]
    fn actual_ifc_choice_marker_disappears_after_remembering_a_method() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir, block) = setup();
        fn marker(app: &OpenCADStudio) -> bool {
            let doc = &app.tabs[app.active_tab].scene.session.document;
            let view = app.xref_ui.xref_manager.view(
                900.,
                crate::ui::dock::Chrome {
                    floating: true,
                    ..Default::default()
                },
                0,
                doc,
            );
            let mut ui =
                iced_test::Simulator::with_size(iced::Settings::default(), (900., 600.), view);
            let label = format!(
                "{} · {}",
                crate::t!("Loaded"),
                crate::tr!("ifc-xref", "choice-needed")
            );
            ui.find(label.as_str()).is_ok()
        }
        app.refresh_xref_manager();
        assert!(
            marker(&app),
            "a loaded legacy reference still needs its first decision"
        );
        offer(&mut app, dir.path(), block);
        apply_method(
            &mut app,
            crate::ui::window::ifc_xref_details::DrawingMethod::Legacy,
        );
        assert!(
            !marker(&app),
            "remembering legacy removes the pending-action indicator"
        );
        app.finish_pending_history(app.active_tab);
        app.undo_steps(1);
        app.refresh_xref_manager();
        assert!(
            marker(&app),
            "undo restores the undecided source policy and its cached marker"
        );
        app.redo_steps(1);
        app.refresh_xref_manager();
        assert!(!marker(&app), "redo refreshes the remembered policy marker");
        offer(&mut app, dir.path(), block);
        apply_method(
            &mut app,
            crate::ui::window::ifc_xref_details::DrawingMethod::Current,
        );
        assert!(
            !marker(&app),
            "current references need no compatibility decision"
        );
    }

    #[test]
    fn actual_ifc_selected_row_gets_details_when_the_palette_opens_without_another_click() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _dir, _) = setup();
        app.refresh_xref_manager();
        let _row = review_row(&mut app); // selection retained by the existing palette
        app.panels_shown.show_external_references = true;
        assert!(app.xref_ui.xref_manager.ifc_details.is_none());
        let before = app.tabs[app.active_tab].scene.session.document.clone();
        let task = app.update(Message::Noop);
        assert!(
            app.xref_ui
                .xref_manager
                .ifc_details
                .as_ref()
                .is_some_and(|s| s.loading),
            "selected IFC must show inspection immediately, without a second row click"
        );
        app.drive_headless_task(task).unwrap();
        assert!(app
            .xref_ui
            .xref_manager
            .ifc_details
            .as_ref()
            .is_some_and(|s| !s.loading));
        assert!(app.xref_ui.ifc_method_review.is_some());
        assert_eq!(app.tabs[app.active_tab].scene.session.document, before);
    }

    #[test]
    fn actual_ifc_repeated_row_selection_coalesces_preparation() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _, _) = setup();
        app.refresh_xref_manager();
        let row = review_row(&mut app);
        let _task = app.inspect_ifc_reference(row.clone());
        let first = app
            .xref_ui
            .xref_manager
            .ifc_details
            .as_ref()
            .unwrap()
            .generation;
        let _ = app.select_ifc_reference_details();
        let _ = app.select_ifc_reference_details();
        assert_eq!(
            app.xref_ui
                .xref_manager
                .ifc_details
                .as_ref()
                .unwrap()
                .generation,
            first
        );
        assert_eq!(app.ifc_inspections.active().unwrap().id, first);
    }
    #[test]
    fn actual_ifc_failed_inspection_releases_the_running_ticket_without_document_edits() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _, _) = setup();
        app.refresh_xref_manager();
        let row = review_row(&mut app);
        let _task = app.inspect_ifc_reference(row.clone());
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let generation = app
            .xref_ui
            .xref_manager
            .ifc_details
            .as_ref()
            .unwrap()
            .generation;
        let _ = app.finish_ifc_reference_review(
            app.tabs[i].id,
            app.tabs[i].document_generation,
            generation,
            row.clone(),
            Err("preparation stopped".into()),
        );
        assert!(app.ifc_inspections.active().is_none());
        assert!(
            !app.xref_ui
                .xref_manager
                .ifc_details
                .as_ref()
                .unwrap()
                .loading
        );
        assert_eq!(app.tabs[i].scene.session.document, before);
        let _task = app.inspect_ifc_reference(row);
        assert!(app.ifc_inspections.active().unwrap().id > generation);
    }
}
