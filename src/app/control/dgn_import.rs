//! Prompt-free DGN model import for the protocol-1 control envelope.

use super::*;
use crate::modules::insert::dgn_import::{
    BuiltImport, DgnImportError, DgnImportOptions, DgnImportRequest, PreparedImport,
};

fn optional_string<'a>(req: &'a Value, key: &str) -> Result<Option<&'a str>, Value> {
    match req.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value)),
        Some(_) => Err(failure(
            "invalid_request",
            format!("{key} must be a string"),
        )),
    }
}

fn dgn_failure(error: DgnImportError) -> Value {
    let mut response = failure(error.code(), error.to_string());
    if let DgnImportError::ModelMissing {
        available_models, ..
    } = &error
    {
        response["available_models"] = json!(available_models);
    }
    response
}

impl OpenCADStudio {
    /// Import a DGN model from named fields, without constructing the
    /// positional -DGNIMPORT command or leaving an interactive prompt active.
    pub(super) fn control_dgn_import(&mut self, req: &Value) -> Result<Task<Message>, Value> {
        let path = string(req, "path")?;
        let model = optional_string(req, "model")?;
        let units = optional_string(req, "units")?;
        let mapping = optional_string(req, "mapping")?;
        let code_page = match req.get("codepage") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_u64()
                    .and_then(|page| u16::try_from(page).ok())
                    .ok_or_else(|| {
                        failure(
                            "invalid_codepage",
                            "codepage must be a nonnegative integer no greater than 65535",
                        )
                    })?,
            ),
        };
        let options = OwnedDgnOptions {
            path: path.to_string(),
            model: model.map(str::to_string),
            units: units.map(str::to_string),
            mapping: mapping.map(str::to_string),
            code_page,
        };
        Ok(self.control_dgn_import_with(options, read_and_prepare))
    }

    /// The request is checked (`from_options` reads the file's models) and
    /// the model read and converted off the UI thread; the import is placed
    /// when the worker ends ([`Self::finish_control_dgn_import`]), and the
    /// operation settles then: with its result, or with the failure it
    /// answered at once before (the same `code` and `error`). The reader is
    /// given, so a test can give one that panics.
    pub(in crate::app) fn control_dgn_import_with(
        &mut self,
        options: OwnedDgnOptions,
        reader: fn(&OwnedDgnOptions) -> Result<(DgnImportRequest, PreparedImport), DgnImportError>,
    ) -> Task<Message> {
        let i = self.active_tab;
        let tab_id = self.tabs[i].id;
        let generation = self.tabs[i].document_generation;
        crate::app::update::background_task(
            "DGNIMPORT",
            move || {
                reader(&options).map(|(request, mut prepared)| {
                    crate::app::commands::read_reference_drawings(&request, &mut prepared);
                    (request, prepared)
                })
            },
            move |read| {
                Message::ImportDialog(
                    crate::ui::window::import_dialogs::ImportDialogMsg::DgnOpPrepared(
                        tab_id,
                        generation,
                        Box::new(read),
                    ),
                )
            },
        )
    }

    /// The end of the operation's read: the import is placed, as the
    /// operation placed it at once before, and the operation's result or
    /// failure is set. An import into the current drawing needs that
    /// drawing as it was; one into a new drawing does not.
    pub(in crate::app) fn finish_control_dgn_import(
        &mut self,
        tab_id: u64,
        generation: u64,
        read: Result<(DgnImportRequest, PreparedImport), DgnImportError>,
    ) -> Task<Message> {
        let (request, prepared) = match read {
            Ok(read) => read,
            Err(error) => {
                self.set_control_failure(dgn_failure(error));
                return Task::none();
            }
        };
        // Into a new drawing: built off the UI thread, and the operation
        // settles when it is in (`finish_control_dgn_build`).
        if !request.current_drawing {
            return self.build_dgn_import(request, prepared, true);
        }
        let Some(i) = self.import_target(tab_id, generation) else {
            self.set_control_failure(failure(
                "document_closed",
                "The drawing to import into was closed or replaced during the read",
            ));
            return Task::none();
        };
        let (task, entities) = self.place_dgn_import(i, &request, prepared);
        self.set_dgn_import_result(&request, entities);
        task
    }

    /// The end of the operation's import into a new drawing: the drawing
    /// built off the UI thread is installed, the operation follows the tab
    /// that holds it (another new one when the drawing it was built for was
    /// closed or changed meanwhile), and its result is set.
    pub(in crate::app) fn finish_control_dgn_build(
        &mut self,
        tab_id: u64,
        generation: u64,
        undo_steps: usize,
        request: DgnImportRequest,
        built: BuiltImport,
    ) -> Task<Message> {
        let (task, i, entities) =
            self.finish_dgn_import_build(tab_id, generation, undo_steps, &request, built);
        self.control_follow_document(i);
        self.set_dgn_import_result(&request, entities);
        task
    }

    fn set_dgn_import_result(&mut self, request: &DgnImportRequest, entities: usize) {
        self.set_control_result(json!({
            "entities": entities,
            "model": request.model,
            "path": request.path,
        }));
    }
}

/// The fields of a `dgn_import` request, owned so that a worker can take
/// them.
#[derive(Clone, Debug, Default)]
pub(in crate::app) struct OwnedDgnOptions {
    pub path: String,
    pub model: Option<String>,
    pub units: Option<String>,
    pub mapping: Option<String>,
    pub code_page: Option<u16>,
}

/// The operation's read, on a worker: the request checked against the
/// file's models, then the model read and converted.
fn read_and_prepare(
    options: &OwnedDgnOptions,
) -> Result<(DgnImportRequest, PreparedImport), DgnImportError> {
    let request = DgnImportRequest::from_options(DgnImportOptions {
        path: &options.path,
        model: options.model.as_deref(),
        units: options.units.as_deref(),
        mapping: options.mapping.as_deref(),
        code_page: options.code_page,
    })?;
    let prepared = crate::modules::insert::dgn_import::prepare_import(&request)?;
    Ok((request, prepared))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::insert::dgn_import::{
        DgnImportSettings, ExistingReference, OwnSettings, ReferenceMode,
    };
    use std::collections::BTreeMap;

    struct RestoreSettings(DgnImportSettings);

    impl Drop for RestoreSettings {
        fn drop(&mut self) {
            crate::modules::insert::dgn_import::set_settings(self.0);
        }
    }

    fn put_word(bytes: &mut [u8], at: usize, value: u16) {
        bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    /// V7 stores a 32-bit integer as its high word followed by its low word,
    /// with each word little-endian.
    fn put_i32(bytes: &mut [u8], at: usize, value: i32) {
        let value = value as u32;
        put_word(bytes, at, (value >> 16) as u16);
        put_word(bytes, at + 2, value as u16);
    }

    /// A V7 header with 1000 subunits per master unit and one 2D line from
    /// (0,0) to (2000,3000) UORs. Zero VAX doubles give it a zero global origin.
    fn minimal_v7_line() -> Vec<u8> {
        const HEADER: usize = 1256;
        const LINE: usize = 52;
        let mut bytes = vec![0u8; HEADER + LINE + 2];
        bytes[0] = 8; // 2D design-file header (type 9 below).
        bytes[1] = 9;
        put_word(&mut bytes, 2, ((HEADER - 4) / 2) as u16);
        put_i32(&mut bytes, 1112, 1000); // subunits / master unit
        put_i32(&mut bytes, 1116, 1); // UORs / subunit
        bytes[1120] = b'm'; // Two-byte fields are zero-padded.
        bytes[1122..1124].copy_from_slice(b"mm");

        let line = HEADER;
        bytes[line] = 1; // level 1
        bytes[line + 1] = 3; // line element
        put_word(&mut bytes, line + 2, ((LINE - 4) / 2) as u16);
        put_i32(&mut bytes, line + 44, 2000);
        put_i32(&mut bytes, line + 48, 3000);
        bytes[HEADER + LINE..].copy_from_slice(&[0xff, 0xff]);
        bytes
    }

    fn entity_census(app: &OpenCADStudio) -> (BTreeMap<String, usize>, Vec<Value>) {
        let scene = &app.tabs[app.active_tab].scene;
        let space = scene.current_layout_block_handle_pub();
        let mut census = BTreeMap::new();
        let mut serialized = Vec::new();
        for entity in scene
            .session.document
            .entities()
            .filter(|entity| entity.common().owner_handle == space)
        {
            *census
                .entry(crate::entities::names::dxf_name(entity).to_string())
                .or_default() += 1;
            serialized.push(serde_json::to_value(entity).expect("entity serializes"));
        }
        (census, serialized)
    }

    fn fresh_drawing() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let response = app.automation_op(r#"{"op":"new"}"#);
        assert_eq!(response["ok"], true, "{response}");
        app
    }

    #[test]
    fn model_errors_carry_the_available_models() {
        let error = dgn_failure(DgnImportError::ModelMissing {
            requested: "Missing".into(),
            path: "site.dgn".into(),
            available_models: vec!["Default".into(), "Site Plan".into()],
        });
        assert_eq!(error["code"], "model_missing");
        assert_eq!(error["available_models"], json!(["Default", "Site Plan"]));
    }

    #[test]
    fn command_and_direct_import_match_for_minimal_v7() {
        let _own = OwnSettings::take();
        let _restore = RestoreSettings(crate::modules::insert::dgn_import::settings());
        let mut legacy = fresh_drawing();
        let mut direct = fresh_drawing();
        crate::modules::insert::dgn_import::set_settings(DgnImportSettings {
            mode: 1,
            explode_text_nodes: false,
            references: ReferenceMode::Ignore,
            existing_reference: ExistingReference::Keep,
            code_page: None,
        });

        let serial = std::process::id();
        let legacy_path = format!("memory://dgn-import-legacy-{serial}.dgn");
        let direct_path = format!("memory://dgn-import-direct-{serial}.dgn");
        let bytes = minimal_v7_line();
        crate::scene::model::pdf_raster::register_source(
            &legacy_path,
            std::sync::Arc::new(bytes.clone()),
        );
        crate::scene::model::pdf_raster::register_source(&direct_path, std::sync::Arc::new(bytes));

        let legacy_undo = legacy.tabs[legacy.active_tab].history.undo_stack.len();
        let direct_undo = direct.tabs[direct.active_tab].history.undo_stack.len();
        let legacy_response = legacy.automation_op(
            &json!({
                "op":"run",
                "cmd":format!("-DGNIMPORT {legacy_path} Default Sub Standard"),
            })
            .to_string(),
        );
        assert_eq!(legacy_response["ok"], true, "{legacy_response}");
        assert_eq!(legacy_response["added"], 1, "{legacy_response}");
        assert_eq!(
            legacy.tabs[legacy.active_tab].history.undo_stack.len(),
            legacy_undo + 1
        );

        let document_id = direct.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
            .as_u64()
            .expect("document id");
        let request = json!({
            "protocol":1,
            "op":"dgn_import",
            "request_id":format!("dgn-import-parity-{serial}"),
            "document_id":document_id,
            "path":direct_path.clone(),
            "model":"default",
            "units":"sub",
            "mapping":"standard",
            "codepage":1252,
        });
        let request_text = request.to_string();
        let direct_response = direct.automation_op(&request_text);
        assert_eq!(direct_response["ok"], true, "{direct_response}");
        assert_eq!(direct_response["status"], "completed");
        assert_eq!(direct_response["result"]["entities"], 1);
        assert_eq!(direct_response["result"]["model"], "Default");
        assert_eq!(direct_response["result"]["path"], direct_path);
        assert!(direct.tabs[direct.active_tab].active_cmd.is_none());
        assert_eq!(
            direct.tabs[direct.active_tab].history.undo_stack.len(),
            direct_undo + 1
        );

        let legacy_census = entity_census(&legacy);
        let direct_census = entity_census(&direct);
        assert_eq!(legacy_census.0.values().sum::<usize>(), 1);
        assert!(legacy_census
            .0
            .keys()
            .any(|name| name.eq_ignore_ascii_case("LINE")));
        assert_eq!(direct_census, legacy_census);
        let scene = &direct.tabs[direct.active_tab].scene;
        let line = scene.session.document.entities().find_map(|entity| match entity {
            document::EntityType::Line(line) => Some(line),
            _ => None,
        });
        let line = line.expect("the V7 line imported");
        assert_eq!(line.start.x, 0.0);
        assert_eq!(line.start.y, 0.0);
        assert_eq!(line.end.x, 2000.0);
        assert_eq!(line.end.y, 3000.0);
        assert_eq!(line.common.layer, "1");

        let replay = direct.automation_op(&request_text);
        assert_eq!(replay, direct_response);
        assert_eq!(entity_census(&direct), direct_census);
        assert_eq!(
            direct.tabs[direct.active_tab].history.undo_stack.len(),
            direct_undo + 1
        );

        let atomic_state = |app: &OpenCADStudio| {
            let tab = &app.tabs[app.active_tab];
            (
                app.tabs.len(),
                tab.id,
                tab.edit_revision,
                tab.scene.epochs.geometry_epoch,
                tab.history.undo_stack.len(),
                tab.active_cmd.is_some(),
                entity_census(app),
            )
        };
        let before_errors = atomic_state(&direct);
        let missing_path = format!("memory://dgn-import-absent-{serial}.dgn");
        for (request, code) in [
            (
                json!({
                    "protocol":1,"op":"dgn_import","request_id":"dgn-missing-model",
                    "document_id":document_id,"path":direct_path,"model":"Missing",
                }),
                "model_missing",
            ),
            (
                json!({
                    "protocol":1,"op":"dgn_import","request_id":"dgn-invalid-file",
                    "document_id":document_id,"path":missing_path,
                }),
                "invalid_dgn",
            ),
        ] {
            let response = direct.automation_op(&request.to_string());
            assert_eq!(response["ok"], false, "{response}");
            assert_eq!(response["code"], code, "{response}");
            assert_eq!(atomic_state(&direct), before_errors, "{response}");
            if code == "model_missing" {
                assert_eq!(response["available_models"], json!(["Default"]));
            }
        }
    }

    /// The settled answer of request `id`.
    fn settled(app: &OpenCADStudio, id: &str) -> Value {
        app.control
            .completed
            .iter()
            .find(|(request, _, _)| request == id)
            .map(|(_, _, response)| response.clone())
            .unwrap_or(Value::Null)
    }

    /// Import settings with DGNIMPORTMODE `mode` (0: a new drawing, 1: the
    /// current drawing). Set them after the app starts: a starting app
    /// applies its own.
    fn import_settings(mode: u8) -> (OwnSettings, RestoreSettings) {
        let own = OwnSettings::take();
        let restore = RestoreSettings(crate::modules::insert::dgn_import::settings());
        crate::modules::insert::dgn_import::set_settings(DgnImportSettings {
            mode,
            explode_text_nodes: false,
            references: ReferenceMode::Ignore,
            existing_reference: ExistingReference::Keep,
            code_page: None,
        });
        (own, restore)
    }

    /// The operation reads on a worker: it is accepted, nothing is imported
    /// until the worker ends, then it settles with its result, in a new
    /// drawing that is current and that the request follows.
    #[test]
    fn the_operation_settles_when_its_worker_ends() {
        let mut app = fresh_drawing();
        let _settings = import_settings(0);
        let path = format!("memory://dgn-op-worker-{}.dgn", std::process::id());
        crate::scene::model::pdf_raster::register_source(
            &path,
            std::sync::Arc::new(minimal_v7_line()),
        );
        let tabs = app.tabs.len();
        let document_id = app.tabs[app.active_tab].id;
        let (response, task) = app.control_request(json!({
            "protocol":1,"op":"dgn_import","request_id":"dgn-op-worker",
            "document_id":document_id,"path":path,
        }));
        assert_eq!(response["status"], "accepted", "{response}");
        assert_eq!(app.tabs.len(), tabs, "nothing is imported during the read");
        app.drive_headless_task(task).expect("the operation's task");
        let settled = settled(&app, "dgn-op-worker");
        assert_eq!(settled["ok"], true, "{settled}");
        assert_eq!(settled["result"]["entities"], 1, "{settled}");
        assert_eq!(app.tabs.len(), tabs + 1);
        assert_ne!(
            app.tabs[app.active_tab].id, document_id,
            "the new drawing is current"
        );
        assert_eq!(
            settled["state"]["document_id"].as_u64(),
            Some(app.tabs[app.active_tab].id),
            "the request follows the new drawing"
        );
    }

    /// Drives the operation's `task` up to the end of its read, lets
    /// `meanwhile` change the app while the new drawing is built, then
    /// drives the rest.
    fn build_with(
        app: &mut OpenCADStudio,
        task: Task<Message>,
        meanwhile: impl FnOnce(&mut OpenCADStudio),
    ) {
        use iced::futures::StreamExt;
        let mut stream = iced_runtime::task::into_stream(task).expect("a task");
        let next = |stream: &mut _| loop {
            match iced::futures::executor::block_on(StreamExt::next(stream)) {
                Some(iced_runtime::Action::Output(message)) => return Some(message),
                Some(_) => {}
                None => return None,
            }
        };
        let read = next(&mut stream).expect("the read's message");
        let build = app.update(read);
        meanwhile(app);
        app.drive_headless_task(build).expect("the build");
        while let Some(message) = next(&mut stream) {
            let task = app.update(message);
            app.drive_headless_task(task).expect("the rest");
        }
    }

    /// The new drawing an import was built for was changed or closed during
    /// the build: the import goes into another new drawing, which the
    /// request follows, and the changed one is left alone.
    #[test]
    fn the_operation_follows_the_drawing_its_import_went_into() {
        for (case, close) in [("changed", false), ("closed", true)] {
            let mut app = fresh_drawing();
            let _settings = import_settings(0);
            let path = format!("memory://dgn-op-{case}-{}.dgn", std::process::id());
            crate::scene::model::pdf_raster::register_source(
                &path,
                std::sync::Arc::new(minimal_v7_line()),
            );
            let document_id = app.tabs[app.active_tab].id;
            let request_id = format!("dgn-op-{case}");
            let (_, task) = app.control_request(json!({
                "protocol":1,"op":"dgn_import","request_id":request_id,
                "document_id":document_id,"path":path,
            }));
            let mut built_for = 0;
            build_with(&mut app, task, |app| {
                let i = app.active_tab;
                built_for = app.tabs[i].id;
                assert_ne!(built_for, document_id, "{case}: the new drawing is open");
                if close {
                    let _ = app.update(Message::Tab(TabMsg::Close(built_for)));
                } else {
                    app.tabs[i].dirty = true;
                }
            });
            let settled = settled(&app, &request_id);
            assert_eq!(settled["ok"], true, "{case}: {settled}");
            assert_eq!(settled["result"]["entities"], 1, "{case}: {settled}");
            let holder = app.tabs[app.active_tab].id;
            assert_ne!(holder, built_for, "{case}: another new drawing");
            assert_eq!(
                settled["state"]["document_id"].as_u64(),
                Some(holder),
                "{case}: the request follows the drawing with the import"
            );
            let lines = |i: usize| {
                app.tabs[i]
                    .scene
                    .session
                    .document
                    .entities()
                    .filter(|e| matches!(e, document::EntityType::Line(_)))
                    .count()
            };
            assert_eq!(lines(app.active_tab), 1, "{case}");
            if let Some(i) = app.tabs.iter().position(|t| t.id == built_for) {
                assert_eq!(lines(i), 0, "{case}: the changed drawing is left alone");
            }
        }
    }

    /// An import into the current drawing fails with `document_closed`
    /// when that drawing was replaced during the read, and places nothing.
    #[test]
    fn a_replaced_drawing_fails_the_operation() {
        let mut app = fresh_drawing();
        let _settings = import_settings(1);
        let path = format!("memory://dgn-op-replaced-{}.dgn", std::process::id());
        crate::scene::model::pdf_raster::register_source(
            &path,
            std::sync::Arc::new(minimal_v7_line()),
        );
        let i = app.active_tab;
        let document_id = app.tabs[i].id;
        let (_, task) = app.control_request(json!({
            "protocol":1,"op":"dgn_import","request_id":"dgn-op-replaced",
            "document_id":document_id,"path":path,
        }));
        app.tabs[i].document_generation += 1;
        let undo = app.tabs[i].history.undo_stack.len();
        app.drive_headless_task(task).expect("the operation's task");
        let settled = settled(&app, "dgn-op-replaced");
        assert_eq!(settled["ok"], false, "{settled}");
        assert_eq!(settled["code"], "document_closed", "{settled}");
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
    }

    /// The folder of the reference file that [`with_a_reference`] gives.
    fn reference_folder() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("ocs-dgn-op-reference-{}", std::process::id()))
    }

    /// The operation's reader for the reference test: the model of
    /// `options.path`, for a new drawing, with one translated reference
    /// attachment ("site.dgn" in [`reference_folder`]).
    fn with_a_reference(
        options: &OwnedDgnOptions,
    ) -> Result<(DgnImportRequest, PreparedImport), DgnImportError> {
        use crate::modules::insert::dgn_import::{prepare_import, PreparedReference};
        let request = DgnImportRequest {
            path: options.path.clone(),
            model: "Default".to_string(),
            sub_units: false,
            explode_text_nodes: false,
            current_drawing: false,
            prefix_duplicates: false,
            references: ReferenceMode::Translate,
            existing_reference: ExistingReference::Prompt,
            code_page: None,
        };
        let prepared = prepare_import(&request)?;
        let reference = PreparedReference {
            reference: Default::default(),
            file: reference_folder().join("site.dgn"),
            model: "Default".to_string(),
            converted: Some(prepared.converted.clone()),
            drawing: None,
        };
        let prepared = PreparedImport {
            references: vec![reference],
            ..prepared
        };
        Ok((request, prepared))
    }

    /// The operation writes and reads its reference drawings on its worker,
    /// as the command does: the drawing is attached from that read, so the
    /// UI thread reads no file. Here the file is gone before the result
    /// reaches it.
    #[test]
    fn the_operation_reads_its_reference_drawings_on_the_worker() {
        let folder = reference_folder();
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = format!("memory://dgn-op-reference-{}.dgn", std::process::id());
        crate::scene::model::pdf_raster::register_source(
            &path,
            std::sync::Arc::new(minimal_v7_line()),
        );
        let mut app = fresh_drawing();
        let task = app.control_dgn_import_with(
            OwnedDgnOptions {
                path,
                ..OwnedDgnOptions::default()
            },
            with_a_reference,
        );
        let message = OpenCADStudio::first_task_message(task);
        let on_worker = folder.join("site-Default.dwg").is_file();
        let _ = std::fs::remove_dir_all(&folder);
        let task = app.update(message);
        app.drive_headless_task(task).expect("the operation's task");
        assert!(on_worker, "the worker writes the drawing");
        let document = &app.tabs[app.active_tab].scene.session.document;
        assert!(document.block_records.get("site - Default").is_some());
        assert!(
            document
                .layers
                .iter()
                .any(|layer| layer.name.starts_with("site - Default|")),
            "the worker's read is merged"
        );
    }

    /// A reader that panics settles the operation as failed, and the app
    /// goes on.
    #[test]
    fn a_reader_panic_fails_the_operation() {
        let mut app = fresh_drawing();
        let errors = app.command_line.error_revision;
        app.control.pending = Some(super::super::Operation {
            id: "dgn-op-panics".to_string(),
            request: json!({"op":"dgn_import"}),
            pending: 1,
            error_revision: errors,
            document_id: None,
            origin_document: app.tabs[app.active_tab].id,
            geometry_revision: 0,
            undo_depth: 0,
            result: json!({}),
            cancelled: false,
            failure: None,
        });
        let task = app.control_dgn_import_with(
            OwnedDgnOptions {
                path: "panics.dgn".to_string(),
                ..OwnedDgnOptions::default()
            },
            |_| panic!("a reader bug"),
        );
        app.drive_headless_task(task).expect("the operation's task");
        app.control.pending.as_mut().unwrap().pending = 0;
        app.control_settle();
        let settled = settled(&app, "dgn-op-panics");
        assert_eq!(settled["ok"], false, "{settled}");
        assert_eq!(
            settled["error"], "DGNIMPORT failed: a reader bug",
            "{settled}"
        );
    }
}
