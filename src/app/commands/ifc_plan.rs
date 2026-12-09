use super::*;
use crate::ifc_plan;
use crate::ui::messages::TabMsg;
use crate::ui::window::ifc_plan::{IfcPlanDialog, IfcPlanMsg, IfcXrefTarget};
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
            self.dialogs.import_dialogs.ifc_plan = Some(IfcPlanDialog::from_previous(previous));
            self.active_modal = Some(IfcPlan);
            return Task::none();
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
            .is_some_and(|state| state.xref.is_some())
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
        state.xref = xref;
        self.dialogs.import_dialogs.ifc_plan = Some(state);
        self.active_modal = Some(crate::app::ModalKind::IfcPlan);
        let ticket = self.start_window_read(crate::app::ModalKind::IfcPlan);
        let path = path.to_owned();
        crate::app::update::background_task(
            "IFC2PLAN",
            move || {
                #[cfg(target_arch = "wasm32")]
                let bytes = if is_xref {
                    crate::io::xref::registered_bytes(&path)
                } else {
                    crate::scene::model::pdf_raster::source_bytes(&path)
                };
                #[cfg(not(target_arch = "wasm32"))]
                let bytes = crate::scene::model::pdf_raster::source_bytes(&path);
                let bytes = bytes.ok_or_else(|| format!("Could not read IFC file: {path}"))?;
                ifc_plan::load_model_for_source(&bytes, ifc_plan::source_basename(&path))
                    .map(std::sync::Arc::new)
            },
            move |result| {
                Message::ToolWindowTask(
                    crate::app::ModalKind::IfcPlan,
                    Box::new(message(IfcPlanMsg::Loaded(ticket, result))),
                )
            },
        )
    }

    pub(super) fn update_ifc_plan(&mut self, event: IfcPlanMsg) -> Task<Message> {
        use crate::app::ModalKind::IfcPlan;
        match event {
            IfcPlanMsg::Picked(ticket, Some(path)) if self.window_read_current(ticket, IfcPlan) => {
                if let Some((tab_id, generation)) = self
                    .dialogs
                    .import_dialogs
                    .ifc_plan
                    .as_ref()
                    .and_then(|state| state.xref.as_ref())
                    .map(|target| (target.tab_id, target.document_generation))
                {
                    return self.read_ifc_slice_into(
                        std::path::Path::new(&path),
                        tab_id,
                        generation,
                    );
                }
                return self.read_ifc_plan(&path);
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
            .filter(|_| self.active_modal == Some(IfcPlan))
        else {
            return Task::none();
        };
        match event {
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
                let model = model.clone();
                if let Some(path) = state.xref.as_ref().map(|target| target.path.clone()) {
                    use crate::io::xref::ifc_slice;
                    let (Some(choice), Some(cut)) = (state.selected.as_ref(), state.cut_offset())
                    else {
                        return Task::none();
                    };
                    let view = match ifc_slice::tracked_view(&model, choice.index, cut, depth) {
                        Ok(view) => view,
                        Err(error) => {
                            state.error = Some(error);
                            return Task::none();
                        }
                    };
                    state.pending = true;
                    state.error = None;
                    let ticket = self.start_window_read(IfcPlan);
                    return crate::app::update::background_task(
                        "IFC XREF",
                        move || {
                            Ok(std::sync::Arc::new(ifc_slice::prepare_attachment(
                                &model, &path, &view,
                            )?))
                        },
                        move |result| message(IfcPlanMsg::XrefGenerated(ticket, result)),
                    );
                }
                let filename = state.filename.clone();
                state.pending = true;
                state.error = None;
                let ticket = self.start_window_read(IfcPlan);
                return crate::app::update::background_task(
                    "IFC2PLAN",
                    move || {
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
                        self.dialogs.import_dialogs.previous_ifc_plan = state.previous();
                        self.close_active_modal();
                        let task = self.update(Message::Tab(TabMsg::New));
                        let i = self.active_tab;
                        self.push_undo_snapshot(i, "IFC2PLAN");
                        let scene = &mut self.tabs[i].scene;
                        scene.session.document.header.insertion_units = 4; // millimetres
                        let mut app_id =
                            document::tables::AppId::new(ifc_plan::source::APPLICATION);
                        app_id.handle = scene.session.document.allocate_handle();
                        let _ = scene.session.document.app_ids.add(app_id);
                        for (name, weight) in ifc_plan::LAYERS {
                            let mut layer = document::tables::Layer::new(name);
                            layer.handle = scene.session.document.allocate_handle();
                            layer.line_weight = document::types::LineWeight::from_value(weight);
                            let _ = scene.session.document.layers.add(layer);
                        }
                        let count = plan.entities.len();
                        scene.add_entities(plan.entities);
                        scene.fit_all();
                        self.tabs[i].dirty = true;
                        self.refresh_layer_panel();
                        self.refresh_properties();
                        self.command_line
                            .push_output(&format!("IFC2PLAN: {count} lines."));
                        return task;
                    }
                    Err(error) => state.error = Some(error),
                }
            }
            IfcPlanMsg::XrefGenerated(_, result) => {
                state.pending = false;
                match result {
                    Ok(ready) => {
                        let Some((tab_id, generation)) = state
                            .xref
                            .as_ref()
                            .map(|target| (target.tab_id, target.document_generation))
                        else {
                            return Task::none();
                        };
                        let Some(i) = self.import_target(tab_id, generation) else {
                            self.close_active_modal();
                            return Task::none();
                        };
                        if i != self.active_tab {
                            self.close_active_modal();
                            self.command_line.push_error(
                                "Attach cancelled: a different drawing became current while the reference was read.",
                            );
                            return Task::none();
                        }
                        let ready = std::sync::Arc::unwrap_or_clone(ready);
                        self.close_active_modal();
                        self.place_ifc_slice(i, &ready.path, &ready.view, ready.read);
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
                self.tabs[i].xref_unloaded.remove(key);
                self.tabs[i].xref_stat_cache.remove(key);
            }
        }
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
        let insert = doc.add_entity(EntityType::Insert(insert)).unwrap();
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
        let _ = app.apply_ifc_reference_method(row);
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
    fn actual_xreload_requires_overview_choice_and_remembers_legacy() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _dir, h) = setup();
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let undo = app.tabs[i].history.undo_stack.len();
        let _ = app.dispatch_command("XRELOAD");
        assert_ne!(app.active_modal, Some(crate::app::ModalKind::IfcPlan));
        assert_eq!(app.tabs[i].scene.session.document, before);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
        // Closing the overview without Apply makes no change.
        offer(&mut app, _dir.path(), h);
        apply_method(
            &mut app,
            crate::ui::window::ifc_xref_details::DrawingMethod::Legacy,
        );
        let _ = app.dispatch_command("XRELOAD");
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
            let _ = app.dispatch_command(command);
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
        app.xref_manager_op(crate::ui::window::xref_manager::XrefPaletteOp::Reload);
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
                let _ = app.dispatch_command(command);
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
                let _ = app.dispatch_command("XRELOAD");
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
        let _ = app.dispatch_command("XRELOAD");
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
        let _ = app.dispatch_command("XRELOAD");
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
