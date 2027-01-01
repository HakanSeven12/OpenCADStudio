//! What a plugin's XDATA write does to the drawing on screen: a record the
//! program reads redraws, a record of the plugin's own does not, and either
//! way the document counts as changed.

use super::*;

const FOREIGN: &str = "DEMO_SURVEY";

/// One name for each kind of record that shows in the drawing or its panels.
const READ: [&str; 22] = [
    "",
    "ACAD",
    "ACAD_DSTYLE",
    "ACAD_DSTYLE_DIMINSPECT",
    "ACAD_DSTYLE_DIMJAG_POSITION",
    "ACAD_MATERIAL_MAPPER",
    "AcadAnnotative",
    "AcAnnotativeData",
    "AcDbBlockRepETag",
    "HATCHBACKGROUNDCOLOR",
    "IsSlice",
    "ThicknessDepth",
    "OCS_BLOCK_CONSTRUCTION",
    "OCS_DRAWVIEW",
    "OCS_GRADING",
    "OCS_PDF_PAGE",
    "OCS_SURFACE_PROPERTIES",
    "OPENAEC_IFC_SOURCE",
    "PE_URL",
    "RevcloudProps",
    "StringName",
    "TEXTMASK",
];

fn drawing() -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let handle = HostSession::new(&mut app, 0).add_entity(EntityType::Point(Point::new()));
    app.tabs[0].take_document_boundary(None, false);
    (app, handle)
}

fn record(application: &str, value: &str) -> ExtendedDataRecord {
    let mut record = ExtendedDataRecord::new(application);
    record.add_value(XDataValue::String(value.to_string()));
    record
}

fn write_undoable(app: &mut OpenCADStudio, handle: Handle, record: ExtendedDataRecord) {
    let mut host = HostSession::new(app, 0);
    host.begin_undo_group("WRITE");
    assert!(host.write_record(handle, record));
    host.end_undo_group();
}

fn value(app: &OpenCADStudio, handle: Handle, application: &str) -> Option<XDataValue> {
    let entity = app.tabs[0].scene.session.document.get_entity(handle)?;
    entity.common().extended_data.get_record(application)?.values.first().cloned()
}

/// Runs `step`; whether it made the drawing on screen stale.
fn redraws(app: &mut OpenCADStudio, step: impl FnOnce(&mut OpenCADStudio)) -> bool {
    let before = app.tabs[0].scene.epochs.geometry_epoch;
    let document = app.tabs[0].scene.epochs.document_epoch();
    step(app);
    let scene = &app.tabs[0].scene;
    assert!(scene.epochs.document_epoch() > document, "the document changed");
    let moved = scene.epochs.geometry_epoch != before;
    let named = scene.replay_since(before).is_none_or(|changes| !changes.is_empty());
    assert_eq!(moved, named, "the number and the journal agree");
    moved
}

#[test]
fn a_record_the_program_reads_redraws() {
    for application in READ {
        let (mut app, handle) = drawing();
        assert!(
            redraws(&mut app, |app| write_undoable(app, handle, record(application, "a"))),
            "write {application:?}"
        );
        assert!(redraws(&mut app, |app| app.undo_steps_reported(1, false)), "U {application:?}");
        assert!(value(&app, handle, application).is_none());
        assert!(redraws(&mut app, |app| app.redo_steps(1)), "REDO {application:?}");
        assert!(value(&app, handle, application).is_some());
        assert!(
            redraws(&mut app, |app| {
                assert!(HostSession::new(app, 0).remove_record(handle, application));
            }),
            "remove {application:?}"
        );
    }
}

#[test]
fn a_class_stamp_redraws() {
    let (mut app, handle) = drawing();
    let class = traverse_class();
    let id = class.class_id.clone();
    app.tabs[0].plugin_classes.declare("opencad.example", class).unwrap();
    assert!(redraws(&mut app, |app| write_undoable(app, handle, record(&id, "a"))));
    assert!(redraws(&mut app, |app| app.undo_steps_reported(1, false)));
    assert!(redraws(&mut app, |app| app.redo_steps(1)));
}

#[test]
fn a_foreign_record_leaves_the_drawing_and_tells_the_plugins() {
    let (mut app, handle) = drawing();
    let told = |app: &mut OpenCADStudio, step: &str| {
        let boundary = app.tabs[0].take_document_boundary(None, false);
        assert_eq!(boundary.modified, vec![handle], "{step}");
        assert!(boundary.added.is_empty() && boundary.deleted.is_empty(), "{step}");
        assert!(!boundary.full_refresh_required, "{step}");
    };
    let text = |value: &str| Some(XDataValue::String(value.to_string()));

    assert!(!redraws(&mut app, |app| {
        assert!(HostSession::new(app, 0).write_record_quiet(handle, record(FOREIGN, "a")));
    }));
    told(&mut app, "write");
    assert!(!redraws(&mut app, |app| write_undoable(app, handle, record(FOREIGN, "b"))));
    app.tabs[0].take_document_boundary(None, false);

    assert!(!redraws(&mut app, |app| app.undo_steps_reported(1, false)));
    assert_eq!(value(&app, handle, FOREIGN), text("a"));
    told(&mut app, "U");
    assert!(!redraws(&mut app, |app| app.redo_steps(1)));
    assert_eq!(value(&app, handle, FOREIGN), text("b"));
    told(&mut app, "REDO");
    // This one tells the plugins itself, by the same list.
    let heard = app.tabs[0].plugin_dirty_epoch;
    assert!(!redraws(&mut app, |app| {
        assert!(HostSession::new(app, 0).remove_record(handle, FOREIGN));
    }));
    let changes = app.tabs[0].scene.changes_since(heard);
    assert_eq!(changes, Some(vec![(handle, crate::scene::ChangeKind::Record)]));
    assert!(app.tabs[0].plugin_dirty_epoch > heard, "the plugins were told");
}

/// What the plugins heard last was a record write, a number the geometry
/// journal does not hold.
#[test]
fn an_edit_after_a_record_write_names_the_edited_object_alone() {
    let (mut app, recorded) = drawing();
    let moved = HostSession::new(&mut app, 0).add_entity(EntityType::Point(Point::new()));
    app.tabs[0].take_document_boundary(None, false);
    for (value, target) in [("a", moved), ("b", recorded)] {
        write_undoable(&mut app, recorded, record(FOREIGN, value));
        let tab = &app.tabs[0];
        assert_eq!(tab.plugin_dirty_epoch, tab.scene.epochs.document_epoch(), "told of the record");
        assert!(tab.plugin_dirty_epoch > tab.scene.epochs.geometry_epoch, "by its own number");
        assert!(redraws(&mut app, |app| {
            let by = crate::command::EntityTransform::Translate(glam::DVec3::X);
            app.tabs[0].scene.transform_entities(&[target], &by);
        }));
        let boundary = app.tabs[0].take_document_boundary(None, false);
        assert_eq!(boundary.modified, vec![target]);
        assert!(boundary.added.is_empty() && boundary.deleted.is_empty());
        assert!(!boundary.full_refresh_required);
    }
}

/// A plugin may open its group again before each write, in case a command of the
/// user closed it. The group's own writes push the joined version out of what is
/// remembered.
#[test]
fn a_joined_group_opened_again_after_many_writes_stays_joined() {
    let (mut app, handle) = drawing();
    app.finish_pending_history(0);
    let steps = |app: &OpenCADStudio| app.tabs[0].history.undo_stack.step_labels(None).len();
    let before = steps(&app);
    write_undoable(&mut app, handle, record(FOREIGN, "a"));
    app.tabs[0].take_document_boundary(None, false);
    let (tab, told) = (app.tabs[0].id, app.tabs[0].scene.epochs.document_epoch());

    for _ in 0..12 {
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group_joining("Follow", tab, told);
        host.add_entity(EntityType::Point(Point::new()));
        app.tabs[0].take_document_boundary(None, false);
    }
    HostSession::new(&mut app, 0).end_undo_group();
    assert_eq!(steps(&app), before + 1, "the write and its follow-up are one step");
}

#[test]
fn a_follow_up_joins_the_record_write_it_answers() {
    let (mut app, handle) = drawing();
    app.finish_pending_history(0);
    let steps = |app: &OpenCADStudio| app.tabs[0].history.undo_stack.step_labels(None).len();
    let before = steps(&app);
    write_undoable(&mut app, handle, record(FOREIGN, "a"));
    app.tabs[0].take_document_boundary(None, false);
    let (tab, told) = (app.tabs[0].id, app.tabs[0].scene.epochs.document_epoch());

    let mut host = HostSession::new(&mut app, 0);
    host.begin_undo_group_joining("Follow", tab, told);
    host.add_entity(EntityType::Point(Point::new()));
    host.end_undo_group();
    drop(host);
    assert_eq!(steps(&app), before + 1, "the write and its follow-up are one step");
}

/// A record of the drawing itself changes no object, yet every write of one is
/// told, so what follows it can join its step.
#[test]
fn a_write_of_a_drawing_record_is_told_and_can_be_joined() {
    let (mut app, _) = drawing();
    app.finish_pending_history(0);
    let entries = |value: &str| {
        let value = document::objects::XRecordValue::String(value.to_string());
        vec![document::objects::XRecordEntry::new(1, value)]
    };
    let steps = |app: &OpenCADStudio| app.tabs[0].history.undo_stack.step_labels(None).len();
    let before = steps(&app);
    let mut told = 0;
    let writes: [&dyn Fn(&mut HostSession<'_>); 3] = [
        &|host| host.create_xrecord(&["DEMO"], "LOG", entries("a")).map(drop).unwrap(),
        &|host| host.update_xrecord(&["DEMO"], "LOG", entries("b")).map(drop).unwrap(),
        &|host| host.delete_xrecord(&["DEMO"], "LOG").map(drop).unwrap(),
    ];
    for write in writes {
        let tab = app.tabs[0].id;
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group_joining("Log", tab, told);
        write(&mut host);
        host.end_undo_group();
        drop(host);
        let now = app.tabs[0].scene.epochs.document_epoch();
        assert!(now > told, "a version of its own");
        assert_eq!(app.plugin_ui.last_plugin_document, Some((tab, now)), "told at once");
        assert!(now > app.tabs[0].scene.epochs.geometry_epoch, "nothing redraws");
        told = now;
    }
    assert_eq!(steps(&app), before + 1, "three writes that follow each other are one step");
}

#[test]
fn a_moved_object_with_a_foreign_record_redraws() {
    let (mut app, handle) = drawing();
    let both = |app: &mut OpenCADStudio| {
        let mut host = HostSession::new(app, 0);
        host.begin_undo_group("BOTH");
        assert!(host.write_record(handle, record(FOREIGN, "a")));
        let mut entity = host.document().get_entity(handle).unwrap().clone();
        let EntityType::Point(point) = &mut entity else { unreachable!() };
        point.location.x += 5.0;
        assert!(host.update_entity(entity));
        host.end_undo_group();
    };
    assert!(redraws(&mut app, both));
    assert!(redraws(&mut app, |app| app.undo_steps_reported(1, false)));
    assert!(redraws(&mut app, |app| app.redo_steps(1)));
}

/// A group that takes back all it made leaves no step, and the redo chain that
/// was there before it still works (#5964). A group that keeps a change does not.
#[test]
fn a_group_that_takes_back_what_it_made_keeps_the_redo_chain() {
    for saved in [false, true] {
        let (mut app, _) = drawing();
        app.finish_pending_history(0);
        let count = |app: &OpenCADStudio| app.tabs[0].scene.session.document.entities().count();
        let steps = |app: &OpenCADStudio| app.tabs[0].history.undo_stack.len();
        let point = || EntityType::Point(Point::new());
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("SHEET");
        host.add_entities(vec![point(); 3]);
        host.end_undo_group();
        let (full, depth) = (count(&app), steps(&app));
        app.undo_steps_reported(1, false);
        app.tabs[0].dirty = !saved;

        for _ in 0..2 {
            let mut host = HostSession::new(&mut app, 0);
            host.begin_undo_group("REPLACE");
            let made = host.add_entities(vec![point(); 5]);
            for handle in made {
                assert!(host.remove_entity(handle));
            }
            host.end_undo_group();
            assert_eq!((count(&app), steps(&app)), (full - 3, depth - 1), "saved: {saved}");
        }
        app.redo_steps(1);
        assert_eq!((count(&app), steps(&app)), (full, depth), "the sheet is back, saved: {saved}");
        let handles: std::collections::HashSet<_> =
            app.tabs[0].scene.session.document.entities().map(|e| e.common().handle).collect();
        assert_eq!(handles.len(), full);
        let next = HostSession::new(&mut app, 0).add_entity(point());
        assert!(!handles.contains(&next), "a handle was given twice");

        app.finish_pending_history(0);
        app.undo_steps_reported(1, false);
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("KEEP");
        let made = host.add_entities(vec![point(); 2]);
        assert!(host.remove_entity(made[0]));
        host.end_undo_group();
        let kept = count(&app);
        app.redo_steps(1);
        assert_eq!(count(&app), kept, "a kept change ends the redo chain");
    }
}

/// What the session keeps by handle goes with its drawing: the next one can
/// have the same handles for other objects (#5965). Undo of CLEAR brings the
/// marks of plugins back with their objects.
#[test]
fn a_new_drawing_takes_over_nothing_kept_by_handle() {
    use crate::ui::messages::DocumentFileMsg;
    let marked = || {
        let (mut app, handle) = drawing();
        app.finish_pending_history(0);
        let visibility = &mut app.tabs[0].scene.session.visibility;
        visibility.reference_only.set(handle, true);
        visibility.object_isolation.hidden.insert(handle);
        let graphics = ocs_session::attached_graphics::AttachedGraphics {
            parts: vec![(EntityType::Point(Point::new()), Default::default())],
            scaled: Vec::new(),
            paper_anchor: None,
            replaces: true,
            source: "mark".into(),
        };
        assert!(visibility.attached_graphics.set("demo", handle, Some(graphics)));
        let session = &mut app.tabs[0].scene.session;
        let entity = session.document.get_entity(handle).expect("object");
        session.visibility.raised.set("demo", entity, 1.0);
        (app, handle)
    };
    let check = |app: &OpenCADStudio, how: &str| {
        let visibility = &app.tabs[0].scene.session.visibility;
        assert!(visibility.attached_graphics.is_empty(), "{how}");
        assert!(visibility.raised.is_empty(), "{how}");
        assert!(visibility.reference_only.is_empty(), "{how}");
        assert!(!visibility.object_isolation.is_active(), "{how}");
    };
    let (mut app, _) = marked();
    assert_eq!(app.automation_op(r#"{"op":"new"}"#)["ok"], true);
    check(&app, "new");
    let (mut app, handle) = marked();
    let _ = app.update(crate::app::Message::DocumentFile(DocumentFileMsg::ClearScene));
    check(&app, "CLEAR");
    app.finish_pending_history(0);
    app.undo_steps_reported(1, false);
    let session = &app.tabs[0].scene.session;
    assert!(session.document.get_entity(handle).is_some());
    assert!(session.visibility.reference_only.is_marked(handle), "undo of CLEAR");
}

/// The first record of an application also registers its name.
#[test]
fn the_first_record_of_an_application_leaves_the_drawing_too() {
    let (mut app, handle) = drawing();
    let registered = |app: &OpenCADStudio| {
        app.tabs[0].scene.session.document.app_ids.get(FOREIGN).map(|entry| entry.handle)
    };
    assert_eq!(registered(&app), None);
    assert!(!redraws(&mut app, |app| write_undoable(app, handle, record(FOREIGN, "a"))));
    let entry = registered(&app);
    assert!(entry.is_some());
    app.tabs[0].take_document_boundary(None, false);
    for undo in [true, false, true] {
        assert!(!redraws(&mut app, |app| {
            if undo { app.undo_steps_reported(1, false) } else { app.redo_steps(1) }
        }));
        assert_eq!(registered(&app), if undo { None } else { entry });
        assert_eq!(value(&app, handle, FOREIGN).is_none(), undo);
        let boundary = app.tabs[0].take_document_boundary(None, false);
        assert_eq!(boundary.modified, vec![handle]);
        assert!(!boundary.full_refresh_required);
    }
}

#[test]
fn a_step_over_a_large_drawing_names_every_object() {
    let (mut app, first) = drawing();
    let points = vec![EntityType::Point(Point::new()); 100_000];
    let mut handles: Vec<Handle> =
        HostSession::new(&mut app, 0).add_entities(points).into_iter().chain([first]).collect();
    handles.sort_unstable();
    app.tabs[0].take_document_boundary(None, false);
    let told = |app: &mut OpenCADStudio, step: &str| {
        let mut boundary = app.tabs[0].take_document_boundary(None, false);
        boundary.modified.sort_unstable();
        assert!(!boundary.full_refresh_required, "{step}");
        assert!(boundary.modified == handles, "{step}: {} named", boundary.modified.len());
    };
    assert!(!redraws(&mut app, |app| {
        let mut host = HostSession::new(app, 0);
        host.begin_undo_group("WRITE");
        for value in ["a", "b"] {
            for &handle in &handles {
                assert!(host.write_record_quiet(handle, record(FOREIGN, value)));
            }
        }
        host.end_undo_group();
    }));
    told(&mut app, "write");
    assert!(!redraws(&mut app, |app| app.undo_steps_reported(1, false)));
    told(&mut app, "U");
    assert!(!redraws(&mut app, |app| app.redo_steps(1)));
    told(&mut app, "REDO");
}

/// Saves the drawing to `path` the way SAVE does.
fn save(app: &mut OpenCADStudio, path: &std::path::Path) -> iced::Task<crate::app::Message> {
    let version = document::DxfVersion::AC1027;
    let (purpose, then) = (crate::app::SavePurpose::Manual, crate::app::SaveContinuation::None);
    app.queue_native_save(
        0,
        crate::app::NativeSave {
            path: path.to_path_buf(),
            version,
            purpose,
            continuation: then,
            set_current_path: true,
            check_external_change: false,
        },
    )
}

fn finish(app: &mut OpenCADStudio, task: iced::Task<crate::app::Message>) {
    use iced::futures::StreamExt;

    let stream = iced_runtime::task::into_stream(task).expect("the save runs a task");
    let actions: Vec<_> = iced::futures::executor::block_on(stream.collect());
    for action in actions {
        if let iced_runtime::Action::Output(message) = action {
            let _ = app.update(message);
        }
    }
}

/// The file on disk lacks what is written after its copy was taken. Meshes
/// that only arrive meanwhile are no change, and hide none.
#[test]
fn a_foreign_record_written_during_a_save_keeps_the_drawing_unsaved() {
    let folder = std::env::temp_dir().join(format!("ocs-record-save-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("scratch folder");
    for meanwhile in ["", "write", "arrive", "write arrive", "arrive write"] {
        let (mut app, handle) = drawing();
        app.tabs[0].dirty = true;
        let task = save(&mut app, &folder.join("meanwhile.dxf"));
        for event in meanwhile.split_whitespace() {
            if event == "write" {
                assert!(HostSession::new(&mut app, 0).write_record(handle, record(FOREIGN, "a")));
            } else {
                let arrived = [(handle, crate::scene::ChangeKind::Modified)];
                app.tabs[0].scene.show_arrived(|scene| scene.bump_entities(&arrived));
            }
        }
        finish(&mut app, task);
        assert_eq!(app.tabs[0].dirty, meanwhile.contains("write"), "meanwhile: {meanwhile:?}");
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// A record alone is work to keep: the drawing counts as edited, the recovery
/// copy and the file hold it, and undo gives back the mark it had. A record
/// the program reads and one it does not are alike in this.
#[test]
fn a_drawing_with_only_a_record_written_is_saved_and_undone_as_any_edit() {
    let folder = std::env::temp_dir().join(format!("ocs-record-kept-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("scratch folder");
    let file = folder.join("plan.dwg");
    for application in [FOREIGN, "PE_URL"] {
        let (mut app, handle) = drawing();
        app.prefs.save_file_path = folder.join("recovery").to_string_lossy().into_owned();
        let kept = |path: &std::path::Path| {
            let document = crate::io::load_file(path).expect("the file opens");
            let entity = document.get_entity(handle).expect("the object is in the file");
            let record = entity.common().extended_data.get_record(application)?;
            record.values.first().cloned()
        };
        let written = Some(XDataValue::String("a".to_string()));

        let task = save(&mut app, &file);
        finish(&mut app, task);
        assert!(!app.tabs[0].dirty, "{application}: saved");
        assert_eq!(kept(&file), None);

        write_undoable(&mut app, handle, record(application, "a"));
        assert!(app.tabs[0].dirty, "{application}: written");
        app.undo_steps_reported(1, false);
        assert!(!app.tabs[0].dirty, "{application}: back at what was saved");
        app.redo_steps(1);
        assert!(app.tabs[0].dirty, "{application}: written again");

        let copy = app.autosave_target(0);
        let task = app.on_autosave();
        finish(&mut app, task);
        assert!(app.tabs[0].dirty, "{application}: a recovery copy is no save");
        let recovered = folder.join("recovered.dwg");
        std::fs::copy(&copy, &recovered).expect("the recovery copy is there");
        assert_eq!(kept(&recovered), written, "{application}: in the recovery copy");

        let task = save(&mut app, &file);
        finish(&mut app, task);
        assert!(!app.tabs[0].dirty, "{application}: saved with the record");
        assert_eq!(kept(&file), written, "{application}: in the file");
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// Graphics a plugin shows with an object change nothing in the drawing, also
/// when the last thing the plugins heard of was a record write.
#[test]
fn attached_graphics_after_a_record_write_are_not_announced() {
    let (mut app, handle) = drawing();
    write_undoable(&mut app, handle, record(FOREIGN, "a"));
    app.notify_plugins_document_changed();
    let told = app.plugin_ui.last_plugin_document;
    app.redraw_attached_graphics(0, &[handle]);
    let now = Some((app.tabs[0].id, app.tabs[0].scene.epochs.document_epoch()));
    assert_ne!(told, now, "the object is drawn again");
    assert_eq!(app.plugin_ui.last_plugin_document, now);
}
