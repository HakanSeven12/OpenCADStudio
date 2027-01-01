//! Dialogs answered by a client, and what is kept for the person.

use super::*;

#[test]
fn control_retry_is_idempotent_and_stale_state_rejected() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let state = app.control_state();
    let req = json!({"op":"run","cmd":"LINE 0,0 10,0","request_id":"line","document_id":state["document_id"],"revision":state["revision"]});
    let (first, t) = app.control_request(req.clone());
    app.drive_headless_task(t).unwrap();
    let repeat = app.control_request(req.clone()).0;
    assert!(repeat["ok"] == true, "{first} {repeat}");
    assert_eq!(app.automation_op(r#"{"op":"entities"}"#)["total"], 1);
    let mut stale = req;
    stale["request_id"] = json!("stale");
    assert_eq!(app.control_request(stale).0["code"], "stale_state");
}
#[test]
fn external_change_modal_actions_are_automatable() {
    let mut app = OpenCADStudio::new_for_test();
    let names = super::super::actions::NAMES;
    for name in [
        "external_change_reload",
        "external_change_overwrite",
        "external_change_save_as",
        "external_change_cancel",
    ] {
        assert!(names.contains(&name), "{name} should be listed");
    }
    // No conflict pending: the action is a harmless no-op, not an error.
    let reply = request(
        &mut app,
        json!({
            "op":"action",
            "request_id":"external-action-noop",
            "name":"external_change_reload"
        }),
    );
    assert_eq!(reply["status"], "completed", "{reply}");
}

fn recoverable_open_failure(app: &mut OpenCADStudio) {
    app.file_jobs.opening = Some(crate::app::OpenProgress {
        id: 7,
        name: "damaged.dwg".to_string(),
        source_path: None,
        size_bytes: 0,
        state: std::sync::Arc::new(crate::io::OpenProgressState::new(
            crate::app::OPEN_PHASE_READING,
        )),
        started: std::time::Instant::now(),
        recovery_error: None,
        recovery_read_stats: None,
        fingerprint: None,
    });
    let _ = app.update(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileOpened(
        7,
        Err(crate::io::OpenLoadError {
            message: "Invalid record at handle 0x5B87, type_code=37".to_string(),
            source_sha256: None,
            read_stats: None,
            recovery_available: true,
        }),
    )));
}

/// A request that fails after it returned settles with that failure
/// (its `code` and `error`) and its `request_id`, as if it had failed
/// at once.
#[test]
fn a_later_failure_settles_with_its_code_and_request_id() {
    let mut app = OpenCADStudio::new_for_test();
    app.control.pending = Some(Operation {
        id: "later-failure".to_string(),
        request: json!({"op":"dgn_import"}),
        pending: 0,
        error_revision: app.command_line.error_revision,
        document_id: None,
        origin_document: app.tabs[app.active_tab].id,
        document_epoch: 0,
        undo_depth: 0,
        result: json!({}),
        cancelled: false,
        failure: None,
    });
    app.set_control_failure(failure("invalid_dgn", "Not a DGN file"));
    app.control_settle();
    let (_, _, response) = app.control.completed.back().expect("settled").clone();
    assert_eq!(
        response,
        json!({"ok":false,"status":"failed","code":"invalid_dgn","error":"Not a DGN file","request_id":"later-failure"})
    );
}

#[test]
fn controlled_open_recovers_instead_of_waiting_on_the_recovery_prompt() {
    let mut app = OpenCADStudio::new_for_test();
    let errors = app.command_line.error_revision;
    app.control.pending = Some(Operation {
        id: "open-damaged".to_string(),
        request: json!({"op":"open","path":"damaged.dwg"}),
        pending: 0,
        error_revision: errors,
        document_id: None,
        origin_document: app.tabs[app.active_tab].id,
        document_epoch: 0,
        undo_depth: 0,
        result: json!({}),
        cancelled: false,
        failure: None,
    });
    recoverable_open_failure(&mut app);
    assert!(app.file_jobs.opening.is_none());
    assert_ne!(
        app.active_modal,
        Some(crate::app::ModalKind::RecoveryPrompt)
    );
    app.control_settle();
    let reply = app
        .control_request(json!({"op":"operation","request_id":"open-damaged"}))
        .0;
    assert_eq!(reply["status"], "failed", "{reply}");
    assert!(app.control.pending.is_none());
}

#[test]
fn recovery_prompt_is_answerable_through_actions() {
    let mut app = OpenCADStudio::new_for_test();
    assert!(super::super::actions::NAMES.contains(&"recovery_accept"));
    let reply = request(
        &mut app,
        json!({"op":"action","request_id":"accept-none","name":"recovery_accept"}),
    );
    assert_eq!(reply["status"], "completed", "{reply}");

    recoverable_open_failure(&mut app);
    assert_eq!(
        app.active_modal,
        Some(crate::app::ModalKind::RecoveryPrompt)
    );
    let reply = request(
        &mut app,
        json!({"op":"action","request_id":"decline","name":"close_modal"}),
    );
    assert_eq!(reply["status"], "completed", "{reply}");
    assert!(app.file_jobs.opening.is_none());
    assert_ne!(
        app.active_modal,
        Some(crate::app::ModalKind::RecoveryPrompt)
    );
}

#[test]
fn close_confirmation_prompt_is_automatable() {
    use crate::app::ModalKind;
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(
        request(&mut app, json!({"op":"new"}))["status"],
        "completed"
    );
    assert_eq!(
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}))["status"],
        "completed"
    );
    let names = super::super::actions::NAMES;
    for name in ["dialog_ok", "dialog_discard", "dialog_cancel"] {
        assert!(names.contains(&name), "{name} should be listed");
    }
    // Cancel dismisses the prompt and leaves the drawing open.
    let closed = request(&mut app, json!({"op":"action","name":"close_document"}));
    assert_eq!(closed["status"], "waiting_input", "{closed}");
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
    let cancelled = request(&mut app, json!({"op":"action","name":"dialog_cancel"}));
    assert_eq!(cancelled["ok"], true, "{cancelled}");
    assert_ne!(app.active_modal, Some(ModalKind::Unsaved));
    assert_eq!(request(&mut app, json!({"op":"entities"}))["total"], 1);
    // Discard closes the drawing without saving it.
    let closed = request(&mut app, json!({"op":"action","name":"close_document"}));
    assert_eq!(closed["status"], "waiting_input", "{closed}");
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
    let discarded = request(&mut app, json!({"op":"action","name":"dialog_discard"}));
    assert_eq!(discarded["ok"], true, "{discarded}");
    assert_ne!(app.active_modal, Some(ModalKind::Unsaved));
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(request(&mut app, json!({"op":"entities"}))["total"], 0);
    // Save closes the drawing through the save flow rather than refusing.
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(
        request(&mut app, json!({"op":"new"}))["status"],
        "completed"
    );
    let path = std::env::temp_dir().join(format!("ocs-close-{}.dwg", session_id()));
    assert_eq!(
        request(&mut app, json!({"op":"save","path":path}))["ok"],
        true
    );
    let drawn = request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    assert_eq!(drawn["ok"], true, "{drawn}");
    let closed = request(&mut app, json!({"op":"action","name":"close_document"}));
    assert_eq!(closed["status"], "waiting_input", "{closed}");
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
    let saved = request(&mut app, json!({"op":"action","name":"dialog_ok"}));
    assert_ne!(saved["code"], "no_dialog", "{saved}");
    assert_ne!(app.active_modal, Some(ModalKind::Unsaved));
    assert!(path.is_file(), "the closed drawing was written to disk");
    let _ = std::fs::remove_file(path);
}

#[test]
fn block_edit_changes_dialog_is_answerable_through_the_automation_bridge() {
    use crate::app::ModalKind;
    use document::entities::{Insert, Line};
    use document::types::Vector3;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "EDIT_ME",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::UNIT_X,
        ))],
    );
    let reference = app.tabs[i]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(Insert::new("EDIT_ME", Vector3::ZERO))))
        .unwrap();
    app.tabs[i].dirty = false;

    let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));
    assert!(app.tabs[i].active_block_edit.is_some());
    let drawn = request(&mut app, json!({"op":"run","cmd":"LINE 0,0 5,0"}));
    assert_eq!(drawn["ok"], true, "{drawn}");

    let _ = app.dispatch_command("BCLOSE");
    assert_eq!(app.active_modal, Some(ModalKind::BlockEditChanges));
    let cancelled = request(&mut app, json!({"op":"action","name":"dialog_cancel"}));
    assert_eq!(cancelled["ok"], true, "{cancelled}");
    assert!(app.tabs[i].active_block_edit.is_some());

    let _ = app.dispatch_command("BCLOSE");
    assert_eq!(app.active_modal, Some(ModalKind::BlockEditChanges));
    let discarded = request(&mut app, json!({"op":"action","name":"dialog_discard"}));
    assert_eq!(discarded["ok"], true, "{discarded}");
    assert!(app.tabs[i].active_block_edit.is_none());

    let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));
    assert!(app.tabs[i].active_block_edit.is_some());
    let drawn = request(&mut app, json!({"op":"run","cmd":"LINE 5,0 10,0"}));
    assert_eq!(drawn["ok"], true, "{drawn}");

    let _ = app.dispatch_command("BCLOSE");
    assert_eq!(app.active_modal, Some(ModalKind::BlockEditChanges));
    let saved = request(&mut app, json!({"op":"action","name":"dialog_ok"}));
    assert_ne!(saved["code"], "no_dialog", "{saved}");
    assert!(app.tabs[i].active_block_edit.is_none());
}

#[test]
fn write_block_dialog_is_answerable_through_the_automation_bridge() {
    use crate::app::ModalKind;
    use document::entities::Line;
    use document::types::Vector3;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session.document
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::UNIT_X,
        )))
        .unwrap();

    let temp = std::env::temp_dir().join(format!("ocs-wblock-{}.dwg", session_id()));
    let _ = std::fs::remove_file(&temp);
    let drawn = request(&mut app, json!({"op":"run","cmd":"SELECTALL"}));
    assert_eq!(drawn["ok"], true, "{drawn}");
    let opened = request(&mut app, json!({"op":"run","cmd":"WBLOCK"}));
    assert_ne!(opened["code"], "bad_request", "{opened}");
    assert_eq!(app.active_modal, Some(ModalKind::WriteBlock));
    for value in [
        "source=objects",
        "object_mode=delete",
        &format!("file={}", temp.to_string_lossy()),
        "unit=6",
    ] {
        let reply = request(
            &mut app,
            json!({"op":"action","name":"wblock_dialog","value":value}),
        );
        assert_eq!(reply["ok"], true, "{value}: {reply}");
    }
    let applied = request(&mut app, json!({"op":"action","name":"dialog_ok"}));
    assert_ne!(applied["code"], "no_dialog", "{applied}");
    assert!(temp.is_file(), "WBLOCK wrote {}", temp.display());
    let _ = std::fs::remove_file(&temp);
    assert_ne!(app.active_modal, Some(ModalKind::WriteBlock));
}

#[test]
fn block_definition_dialog_fields_are_automatable() {
    use crate::app::ModalKind;
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(
        request(&mut app, json!({"op":"new"}))["status"],
        "completed"
    );
    let drawn = request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    assert_eq!(drawn["ok"], true, "{drawn}");
    let selected = request(&mut app, json!({"op":"run","cmd":"SELECTALL"}));
    assert_eq!(selected["ok"], true, "{selected}");
    let opened = request(&mut app, json!({"op":"run","cmd":"BLOCK"}));
    assert_ne!(opened["code"], "bad_request", "{opened}");
    assert_eq!(app.active_modal, Some(ModalKind::BlockDefinition));
    for value in [
        "name=ROBOT_BA_5",
        "base_on_screen=1",
        "base_x=2.5",
        "base_y=7.125",
        "base_z=0.5",
        "mode=convert",
        "annotative=1",
        "scale_uniformly=1",
        "allow_exploding=0",
        "match_orientation=1",
        "unit=4",
        "description=A welded part",
    ] {
        let reply = request(
            &mut app,
            json!({"op":"action","name":"block_def_dialog","value":value}),
        );
        assert_eq!(reply["ok"], true, "{value}: {reply}");
    }
    let applied = request(&mut app, json!({"op":"action","name":"dialog_ok"}));
    assert_ne!(applied["code"], "no_dialog", "{applied}");
    assert_ne!(app.active_modal, Some(ModalKind::BlockDefinition));
    let record = app.tabs[app.active_tab]
        .scene
        .session.document
        .block_records
        .get("ROBOT_BA_5")
        .cloned();
    let record = record.expect("the definition was created through the bridge");
    assert_eq!(record.units, 4, "the unit was applied");
    // The definition's own base point stays ZERO by contract; the picked
    // base becomes the position of the convert-mode reference.
    let placed_base = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            document::EntityType::Insert(ins) if ins.block_name == "ROBOT_BA_5" => {
                Some(ins.insert_point)
            }
            _ => None,
        })
        .expect("convert mode placed a reference of the new definition");
    assert!(
        (placed_base.x - 2.5).abs() < 1e-9
            && (placed_base.y - 7.125).abs() < 1e-9
            && (placed_base.z - 0.5).abs() < 1e-9,
        "the typed base point was applied: {placed_base:?}"
    );
    assert!(!record.explodable, "allow_exploding=0 was applied");
    assert!(record.scale_uniformly, "scale_uniformly was applied");
    assert!(
        record.description.contains("welded part"),
        "description was applied: {}",
        record.description
    );
}

#[test]
fn pending_request_id_reuse_rejects_changed_payload() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    assert_eq!(
        request(&mut app, json!({"op":"new"}))["status"],
        "completed"
    );

    let pending = request(
        &mut app,
        json!({
            "op":"user_select",
            "request_id":"pending-reuse",
            "prompt":"pick the first object"
        }),
    );
    assert_eq!(pending["status"], "running", "{pending}");

    let changed = request(
        &mut app,
        json!({
            "op":"user_select",
            "request_id":"pending-reuse",
            "prompt":"pick a different object"
        }),
    );
    assert_eq!(changed["code"], "request_id_reused", "{changed}");
    assert!(
        changed["error"].as_str().unwrap().contains("pending-reuse"),
        "{changed}"
    );

    let cancelled = request(
        &mut app,
        json!({"op":"cancel","request_id":"cancel-pending-reuse"}),
    );
    assert_eq!(cancelled["status"], "cancelled", "{cancelled}");
}

#[test]
fn control_errors_and_missing_entities_do_not_report_success() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let result = request(&mut app, json!({"op":"run","cmd":"NONEXISTENT_COMMAND"}));
    assert_eq!(result["status"], "failed", "{result}");
    assert_eq!(
        request(&mut app, json!({"op":"select","handles":["FFFFFFFF"]}))["code"],
        "entity_absent"
    );
    assert_eq!(
        app.automation_op(r#"{"op":"run","cmd":"NONEXISTENT_COMMAND"}"#)["ok"],
        false
    );
}
#[test]
fn cancel_ends_the_started_command() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let started = request(&mut app, json!({"op":"start","cmd":"PURGE"}));
    assert_eq!(started["status"], "waiting_input", "{started}");
    // A dialog left open by the load (missing fonts) takes the first Esc.
    app.active_modal = Some(crate::app::ModalKind::MissingFonts);
    let cancelled = request(&mut app, json!({"op":"cancel"}));
    assert_eq!(cancelled["state"]["command"], Value::Null, "{cancelled}");
    let next = request(&mut app, json!({"op":"start","cmd":"LINE"}));
    assert_eq!(next["status"], "waiting_input", "{next}");
}
#[test]
fn cancel_of_another_clients_command_needs_force() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let id = app.control_state()["document_id"].clone();
    let send = |app: &mut OpenCADStudio, extra: Value| {
        let mut req = json!({
            "protocol":1,
            "request_id":format!("force-{}", app.control.serial),
            "document_id":id.clone(),
        });
        req.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let (reply, task) = app.control_request(req);
        app.drive_headless_task(task).unwrap();
        reply
    };
    send(&mut app, json!({"op":"start","cmd":"LINE","client_id":"a"}));
    assert_eq!(app.control_state()["command_owner_client_id"], "a");
    let refused = send(&mut app, json!({"op":"cancel","client_id":"b"}));
    assert_eq!(refused["code"], "command_busy");
    assert_eq!(refused["owner_client_id"], "a");
    assert!(!app.control_state()["command"].is_null());
    let forced = send(
        &mut app,
        json!({"op":"cancel","client_id":"b","force":true}),
    );
    assert_ne!(forced["code"], "command_busy");
    assert!(app.control_state()["command"].is_null());
}

/// A client clicks and drags in the previews of a dialog that take it, and
/// the plugin answers with another picture (API v114).
#[test]
fn a_preview_is_clicked_and_dragged_by_a_client() {
    use crate::command::{CadCommand, CmdResult, DialogCommand};
    use ocs_plugin_api::dialog::{
        DialogActionResponse, DialogControl, DialogDef, DialogEvent, DialogValue, PointerUse,
        SketchItem,
    };
    type Events = std::sync::Arc<std::sync::Mutex<Vec<DialogEvent>>>;
    struct Own(Events);
    impl CadCommand for Own {
        fn name(&self) -> &'static str {
            "PREVIEWTEST"
        }
        fn prompt(&self) -> String {
            "Preview".into()
        }
        fn on_point(&mut self, _: glam::DVec3) -> CmdResult {
            CmdResult::Cancel
        }
        fn on_enter(&mut self) -> CmdResult {
            CmdResult::Cancel
        }
        fn dialog_command(&self) -> Option<&dyn DialogCommand> {
            Some(self)
        }
        fn dialog_command_mut(&mut self) -> Option<&mut dyn DialogCommand> {
            Some(self)
        }
    }
    impl DialogCommand for Own {
        fn on_dialog_action(&mut self, event: DialogEvent) -> DialogActionResponse {
            let id = event.control_id.clone();
            self.0.lock().unwrap().push(event);
            DialogActionResponse::UpdateValues([(id, DialogValue::Sketch(vec![mark()]))].into())
        }
    }
    fn mark() -> SketchItem {
        SketchItem::Line {
            from: [0.0; 2],
            to: [9.0; 2],
            color: None,
        }
    }
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let events = Events::default();
    let i = app.active_tab;
    app.tabs[i].active_cmd = Some(Box::new(Own(events.clone())));
    app.control.owner = Some((app.tabs[i].id, "test".into()));
    let ids = ["none", "click", "drag", "live", "off", "hidden"];
    let def = ids.into_iter().fold(DialogDef::new("Preview"), |def, id| {
        let items = Vec::new();
        def.with_control(DialogControl::Sketch {
            id: id.into(),
            width: 90.0,
            height: 90.0,
            items,
        })
    });
    app.open_plugin_dialog(
        def.pointer("click", PointerUse::Click)
            .pointer("drag", PointerUse::Drag)
            .pointer("live", PointerUse::Live)
            .pointer("off", PointerUse::Live)
            .pointer("hidden", PointerUse::Live)
            .hidden("hidden")
            .disabled("off"),
    );
    let mut act = |value: &str| {
        let reply = request(
            &mut app,
            json!({"op":"action","name":"plugin_dialog","value":value}),
        );
        let heard: Vec<_> = std::mem::take(&mut *events.lock().unwrap())
            .into_iter()
            .map(|event| (event.control_id, event.action, event.value))
            .collect();
        (reply, heard)
    };
    let told = |id: &str, action: &str, points: &[[f32; 2]]| {
        let points = Some(DialogValue::PreviewPoints(points.to_vec()));
        (id.to_owned(), action.to_owned(), points)
    };
    for id in ["click", "drag", "live"] {
        let (reply, heard) = act(&format!("{id}=10,20.5"));
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(heard, [told(id, "click", &[[10.0, 20.5]])]);
    }
    let points = [[10.0, 20.0], [-5.0, 40.0]];
    assert_eq!(act("drag=10,20>-5,40").1, [told("drag", "drop", &points)]);
    let both = [told("live", "drag", &points), told("live", "drop", &points)];
    assert_eq!(act("live=10,20>-5,40").1, both);
    for wrong in [
        "none=1,1",
        "off=1,1",
        "hidden=1,1",
        "click=1,1>2,2",
        "live=a,b",
        "live=1",
        "live=1,nan",
        "live=1,1>2",
    ] {
        let (reply, heard) = act(wrong);
        assert_eq!(reply["code"], "invalid_value", "{wrong}: {reply}");
        assert!(heard.is_empty(), "{wrong}");
    }
    // An event that waited while the plugin opened another window.
    let late = |id: &str| {
        use crate::ui::window::plugin_dialog::PluginDialogMsg as D;
        let points = Some(DialogValue::PreviewPoints(points.to_vec()));
        Message::PluginDialog(D::ControlEvent(id.into(), "drop".into(), points))
    };
    let _ = app.update(late("gone"));
    assert!(events.lock().unwrap().is_empty());
    let _ = app.update(late("live"));
    assert_eq!(events.lock().unwrap().len(), 1);
    let dialog = app.plugins.plugin_dialog_state.as_ref().expect("open");
    assert_eq!(dialog.sketches.get("live"), Some(&vec![mark()]));
    assert_eq!(dialog.sketches.get("none"), None);
}

/// #3450 B2: the bridge reads and fills an open plugin dialog and
/// confirms it. A6: a plugin greys a ribbon button out and shows status
/// text.
#[test]
fn plugin_dialog_is_driven_and_the_plugin_sets_ribbon_and_status() {
    use ocs_plugin_api::dialog::{DialogControl, DialogDef};
    use ocs_plugin_api::host::HostApi;
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app.open_plugin_dialog(
        DialogDef::new("Route")
            .with_control(DialogControl::Text {
                id: "name".into(),
                label: "Name".into(),
                default: String::new(),
            })
            .with_control(DialogControl::Checkbox {
                id: "lit".into(),
                label: "Lit".into(),
                default: false,
            })
            .with_control(DialogControl::Choice {
                id: "kind".into(),
                label: "Kind".into(),
                options: vec!["Cable".into(), "Duct".into()],
                default_index: 0,
            }),
    );
    let action = |app: &mut OpenCADStudio, value: &str| {
        request(app, json!({"op":"action","name":"plugin_dialog","value":value}))
    };
    for value in ["name=K-12", "lit=1", "kind=Duct"] {
        let reply = action(&mut app, value);
        assert_eq!(reply["ok"], true, "{value}: {reply}");
    }
    assert_eq!(action(&mut app, "nosuch=1")["code"], "no_control");
    assert_eq!(action(&mut app, "kind=Pole")["code"], "invalid_value");
    let dialog = app.control_state()["plugin_dialog"].clone();
    assert_eq!(dialog["title"], "Route");
    assert_eq!(dialog["values"]["name"], json!({"Text":"K-12"}));
    assert_eq!(dialog["values"]["lit"], json!({"Bool":true}));
    assert_eq!(dialog["values"]["kind"]["Choice"]["text"], "Duct");
    assert_eq!(action(&mut app, "submit")["ok"], true);
    assert!(app.plugins.plugin_dialog_state.is_none());
    assert_eq!(action(&mut app, "submit")["code"], "no_dialog");

    let tab = app.active_tab;
    let mut host = crate::plugin::host::HostSession::new(&mut app, tab);
    assert!(!host.set_ribbon_enabled("NO_SUCH_TOOL", false));
    assert!(host.set_ribbon_enabled("LINE", false));
    assert!(host.set_status_text("acme/terrain", Some("Terrain: none")));
    drop(host);
    let _ = request(&mut app, json!({"op":"action","name":"ribbon_press","value":"draw/LINE"}));
    assert!(app.tabs[tab].active_cmd.is_none(), "a greyed tool does not start");
    assert_eq!(app.tabs[tab].plugin_status["acme/terrain"], "Terrain: none");
    // Another drawing has its own ribbon and status state.
    request(&mut app, json!({"op":"new"}));
    assert_ne!(app.active_tab, tab);
    assert!(app.tabs[app.active_tab].plugin_disabled_tools.is_empty());
    assert!(app.tabs[app.active_tab].plugin_status.is_empty());
    app.active_tab = tab;
    let mut host = crate::plugin::host::HostSession::new(&mut app, tab);
    assert!(host.set_ribbon_enabled("LINE", true));
    assert!(host.set_status_text("acme/terrain", None));
    drop(host);
    assert!(app.tabs[tab].plugin_disabled_tools.is_empty());
    assert!(app.tabs[tab].plugin_status.is_empty());
}

/// API v92: a list row of a panel is clicked, opened, ticked and its button
/// pressed over the bridge, each reaching the plugin as its own action.
#[test]
fn a_plugin_list_row_is_driven() {
    use ocs_plugin_api::dialog::{DialogControl, ListTreeRow, PanelDef, RowMark, TextStyle};
    use ocs_plugin_api::host::HostApi;
    let mut app = OpenCADStudio::new_for_test();
    let row = |id: &str, mark, button: Option<String>| DialogControl::ListRow {
        id: id.into(),
        title: id.into(),
        detail: None,
        detail_style: TextStyle::Normal,
        mark,
        note: None,
        tree: ListTreeRow { depth: 0, expanded: button.is_some().then_some(false) },
        button,
        icon: None,
        heads_group: false,
    };
    let panel = PanelDef::new("map", "Map")
        .with_control(row("roads", Some(RowMark::Eye(false)), Some("Add".into())))
        .with_control(row("plain", None, None));
    assert!(crate::plugin::host::HostSession::new(&mut app, 0).register_panel(panel));
    let mut act = |id: &str, action: &str, value: Value| {
        crate::plugin::v4_support::take_test_dispatch_log();
        let reply = request(
            &mut app,
            json!({"op":"panel_action","panel_id":"map","control_id":id,"action":action,"value":value}),
        );
        let mark = app.plugin_panels["map"].bool_values.get("roads").copied();
        // The first request also tells the plugins about the drawing.
        let mut heard = crate::plugin::v4_support::take_test_dispatch_log();
        heard.retain(|notification| notification.starts_with("PanelAction"));
        (reply["ok"] == true, heard, mark)
    };
    let heard = |action: &str| vec![format!("PanelAction(map.roads, {action})")];
    assert_eq!(act("roads", "click", Value::Null), (true, heard("click"), Some(false)));
    assert_eq!(act("roads", "toggle", Value::Null), (true, heard("toggle"), Some(false)));
    assert_eq!(act("roads", "button", Value::Null), (true, heard("button"), Some(false)));
    assert_eq!(act("roads", "change", json!(true)), (true, heard("change"), Some(true)));
    assert!(!act("plain", "change", json!(true)).0);
    assert!(!act("plain", "toggle", Value::Null).0);
    assert!(!act("plain", "button", Value::Null).0);
}

/// API v115: a client of the bridge cannot use a control that is kept for
/// the person at the screen, by whatever way; that person can.
#[test]
fn a_client_cannot_use_what_is_kept_for_the_person() {
    use crate::ui::window::plugin_dialog::PluginDialogMsg as D;
    use crate::ui::window::plugin_panel::PluginPanelMsg as P;
    use ocs_plugin_api::dialog::{DialogControl, DialogDef, PanelDef, CONFIRM_ID};
    use ocs_plugin_api::host::HostApi;
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let button = |id: &str, action: Option<&str>| DialogControl::Button {
        id: id.into(),
        label: id.into(),
        action: action.map(Into::into),
        align_h: None,
        width: None,
    };
    let always = DialogControl::Checkbox { id: "always".into(), label: "Always".into(), default: false };
    let heard = || {
        let mut log = crate::plugin::v4_support::take_test_dispatch_log();
        log.retain(|notification| notification.starts_with("PanelAction"));
        log
    };

    let panel = PanelDef::new("sources", "Sources")
        .with_control(button("allow", None))
        .with_control(button("line", Some("LINE")))
        .with_control(button("deny", None))
        .with_control(always.clone())
        .with_person_only("allow")
        .with_person_only("line")
        .with_person_only("always");
    assert!(crate::plugin::host::HostSession::new(&mut app, 0).register_panel(panel));
    assert_eq!(app.control_state()["plugin_panels"][0]["person_only"], json!(["allow", "line", "always"]));
    heard();
    for (op, id, value) in [
        ("panel_action", "allow", Value::Null),
        ("panel_button", "line", Value::Null),
        ("panel_action", "always", json!(true)),
    ] {
        let action = if value.is_null() { "click" } else { "change" };
        let reply = request(
            &mut app,
            json!({"op":op,"panel_id":"sources","control_id":id,"action":action,"value":value}),
        );
        assert_eq!((&reply["ok"], &reply["code"]), (&json!(false), &json!("person_only")), "{id}: {reply}");
    }
    assert!(heard().is_empty());
    assert!(!app.plugin_panels["sources"].bool_values["always"]);
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    let reply = request(&mut app, json!({"op":"panel_action","panel_id":"sources","control_id":"deny"}));
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(heard(), ["PanelAction(sources.deny, click)"]);
    let _ = app.update(Message::PluginPanel(P::ButtonClick("sources".into(), "allow".into(), None)));
    assert_eq!(heard(), ["PanelAction(sources.allow, click)"]);

    let open = |app: &mut OpenCADStudio| {
        app.open_plugin_dialog(
            DialogDef::new("Permission")
                .with_control(button("allow", None))
                .with_control(always.clone())
                .person_only("allow")
                .person_only("always")
                .person_only(CONFIRM_ID),
        )
    };
    open(&mut app);
    assert_eq!(app.control_state()["plugin_dialog"]["person_only"], json!(["allow", "always", "accept"]));
    for asked in ["button=allow", "always=1", "submit"] {
        let reply = request(&mut app, json!({"op":"action","name":"plugin_dialog","value":asked}));
        assert_eq!(reply["code"], "person_only", "{asked}: {reply}");
    }
    assert!(heard().is_empty());
    assert!(!app.plugins.plugin_dialog_state.as_ref().expect("open").bool_values["always"]);
    let reply = request(&mut app, json!({"op":"action","name":"plugin_dialog","value":"cancel"}));
    assert_ne!(reply["code"], "person_only", "{reply}");
    assert!(app.plugins.plugin_dialog_state.is_none());
    open(&mut app);
    let _ = app.update(Message::PluginDialog(D::Submit));
    assert!(app.plugins.plugin_dialog_state.is_none());
}

#[test]
fn direct_user_input_takes_command_ownership() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"start","cmd":"LINE"}));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
    let result = request(
        &mut app,
        json!({"op":"input","kind":"point","point":[10.,0.,0.]}),
    );
    assert_eq!(result["code"], "command_busy");
    assert_eq!(result["command"], "LINE");
    assert_eq!(
        result["owner_client_id"],
        Value::Null,
        "the user holds it now"
    );
}

/// The Customize window with a new title for a toolbar that is not applied.
fn customize_with_an_edit(title: &str) -> OpenCADStudio {
    use crate::ui::window::cui_editor::Msg;
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let _ = app.open_customize(Some("TB_Draw".into()));
    let _ = app.update_cui_editor(Msg::Title(title.into()));
    assert!(app.cui_draft_changed());
    app
}

/// OK, Cancel and Discard press the buttons of the Customize window too, and
/// a client can close the window that it opened.
#[test]
fn the_customize_window_is_automatable() {
    use crate::app::ModalKind;
    use crate::ui::window::cui_editor::Dialog;
    let _file = crate::app::update::customization_file_lock();
    let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    let title = |app: &OpenCADStudio| app.cui.resolved().toolbar("TB_Draw").unwrap().title.clone();
    let press = |app: &mut OpenCADStudio, name: &str| {
        let reply = request(app, json!({"op":"action","name":name}));
        assert_eq!(reply["ok"], true, "{name}: {reply}");
    };

    // OK applies the edit and closes.
    let mut app = customize_with_an_edit("By OK");
    press(&mut app, "dialog_ok");
    assert!(!app.dialog_open(ModalKind::Cui));
    assert_eq!(title(&app), "By OK");

    // Discard drops it and closes.
    let mut app = customize_with_an_edit("By Discard");
    press(&mut app, "dialog_discard");
    assert!(!app.dialog_open(ModalKind::Cui));
    assert_eq!(title(&app), "Draw");

    // Cancel asks first, as the button does; the three answer that question.
    let asks = |app: &OpenCADStudio| {
        app.cui_editor
            .as_ref()
            .and_then(|state| state.dialog.clone())
            == Some(Dialog::ConfirmClose)
    };
    let mut app = customize_with_an_edit("By Cancel");
    press(&mut app, "dialog_cancel");
    assert!(asks(&app) && app.dialog_open(ModalKind::Cui));
    press(&mut app, "dialog_cancel");
    assert!(!asks(&app) && app.dialog_open(ModalKind::Cui));
    press(&mut app, "dialog_cancel");
    press(&mut app, "dialog_discard");
    assert!(!app.dialog_open(ModalKind::Cui));
    assert_eq!(title(&app), "Draw");
    let mut app = customize_with_an_edit("By Answer");
    press(&mut app, "dialog_cancel");
    press(&mut app, "dialog_ok");
    assert!(!app.dialog_open(ModalKind::Cui));
    assert_eq!(title(&app), "By Answer");

    // With no edit Cancel closes at once.
    let _ = app.open_customize(None);
    press(&mut app, "dialog_cancel");
    assert!(!app.dialog_open(ModalKind::Cui));
    let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
}

/// A smaller dialog of the Customize window is in front of it, so it takes
/// OK and Cancel, as it takes Enter and Esc. The window stays as it was.
#[test]
fn a_dialog_in_front_of_the_customize_window_answers_first() {
    use crate::app::ModalKind;
    use crate::ui::cui::changes::Part;
    use crate::ui::window::cui_editor::{Dialog, Msg, Then};
    let _file = crate::app::update::customization_file_lock();
    let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    let mut app = customize_with_an_edit("Not applied");
    let notice = Dialog::Notice("Refused".into(), "Why".into());
    for dialog in [Dialog::Manage, notice] {
        for name in ["dialog_ok", "dialog_cancel"] {
            let _ = app.update_cui_editor(Msg::Dialog(Some(dialog.clone())));
            // Neither dialog has a Discard button.
            let refused = request(&mut app, json!({"op":"action","name":"dialog_discard"}));
            assert_eq!(refused["code"], "no_dialog", "{refused}");
            // What Manage puts back with its own OK.
            let unchecked = Part::Partial("NOT LOADED".into());
            let state = app.cui_editor.as_mut().expect("the window is open");
            state.manage.unchecked = [unchecked].into();
            let reply = request(&mut app, json!({"op":"action","name":name}));
            assert_eq!(reply["ok"], true, "{name}: {reply}");
            let state = app.cui_editor.as_ref().expect("the window is open");
            assert_eq!(state.dialog, None, "{name}");
            if dialog == Dialog::Manage && name == "dialog_ok" {
                assert!(state.manage.unchecked.is_empty(), "Manage did its work");
            }
            assert!(app.cui_draft_changed(), "{name} applied the edit");
        }
    }
    // This one asks for a click: nothing is overwritten from a script, and a
    // script is not told that it was.
    let changed = Dialog::PartialChanged("MINE".into(), "mine.cui".into(), Then::Stay);
    let _ = app.update_cui_editor(Msg::Dialog(Some(changed.clone())));
    let refused = request(&mut app, json!({"op":"action","name":"dialog_ok"}));
    assert_eq!(refused["code"], "no_dialog", "{refused}");
    let front = app
        .cui_editor
        .as_ref()
        .and_then(|state| state.dialog.clone());
    assert_eq!(front, Some(changed));
    assert!(app.dialog_open(ModalKind::Cui));
    let title = &app.cui.resolved().toolbar("TB_Draw").unwrap().title;
    assert_ne!(title, "Not applied");
}

/// A tab that the workspace leaves out is not there for the user to press.
#[test]
fn a_ribbon_tab_that_does_not_show_is_refused() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let pick = |app: &mut OpenCADStudio, tab: &str| {
        request(app, json!({"op":"action","name":"ribbon_tab","value":tab}))
    };
    assert_eq!(pick(&mut app, "draw")["ok"], true);
    app.ribbon
        .set_workspace_tabs(Some(vec!["draw".into(), "annotate".into()]));
    let hidden = pick(&mut app, "insert");
    assert_eq!(hidden["code"], "tab_hidden", "{hidden}");
    assert_eq!(pick(&mut app, "annotate")["ok"], true);
    assert_eq!(pick(&mut app, "no_such_tab")["code"], "no_tab");
    app.ribbon.set_workspace_tabs(None);
    assert_eq!(pick(&mut app, "insert")["ok"], true);
}
