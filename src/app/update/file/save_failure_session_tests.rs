//! What a save that fails leaves in the session: the message, the edited
//! mark, the path of the drawing and its recovery copy. A save that fails
//! from the close prompt or at quit keeps the drawing open.

use crate::app::{
    Message, ModalKind, OpenCADStudio, PendingClose, SaveContinuation, SaveOutcome, SavePurpose,
};
use iced::futures::StreamExt;
use std::path::{Path, PathBuf};
use crate::ui::messages::SaveMsg;
use crate::ui::messages::ExternalChangeMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::UnsavedDialogMsg;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "ocs-save-session-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("scratch folder");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An app with one edited drawing saved at `plan.dxf`, and its recovery
/// copies in the `recovery` folder of `scratch`.
fn app_with_saved_drawing(scratch: &Scratch) -> (OpenCADStudio, PathBuf) {
    app_with_drawing_saved_as(scratch, "dxf")
}

fn app_with_drawing_saved_as(scratch: &Scratch, ext: &str) -> (OpenCADStudio, PathBuf) {
    let mut app = OpenCADStudio::new_for_test();
    app.prefs.save_file_path = scratch.0.join("recovery").to_string_lossy().into_owned();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = app.tabs.len() - 1;
    let drawing = scratch.0.join("plan").with_extension(ext);
    app.save_warnings.conversion_loss_allowed = true;
    let saved = save(&mut app, &drawing, SavePurpose::SaveAs);
    assert!(saved.result.is_ok(), "{:?}", saved.result);
    let _ = app.on_save_finished(saved);
    let i = app.active_tab;
    assert_eq!(app.tabs[i].current_path.as_deref(), Some(drawing.as_path()));
    app.tabs[i].dirty = true;
    (app, drawing)
}

fn add_alignment(app: &mut OpenCADStudio) {
    let i = app.active_tab;
    let line = app.tabs[i].scene.add_entity(document::EntityType::LwPolyline(
        document::entities::LwPolyline::from_points(vec![
            document::types::Vector2::new(0.0, 0.0),
            document::types::Vector2::new(100.0, 0.0),
            document::types::Vector2::new(100.0, 80.0),
        ]),
    ));
    let request = crate::modules::surface::command::SurfaceRequest {
        command: "CREATEALIGNMENT",
        objects: [vec![line], Vec::new(), Vec::new()],
        values: std::collections::HashMap::from([("radius", 20.0)]),
        ..Default::default()
    };
    app.civil(i, &request).unwrap();
    assert_eq!(alignments(app), 1);
    app.tabs[i].dirty = true;
}

/// Runs the save worker of `task` and returns its result, not yet given to
/// the app.
fn finished(task: iced::Task<Message>) -> SaveOutcome {
    let mut stream = iced_runtime::task::into_stream(task).expect("the save runs a task");
    while let Some(action) = iced::futures::executor::block_on(stream.next()) {
        if let iced_runtime::Action::Output(Message::Save(SaveMsg::Finished(outcome))) = action {
            return outcome;
        }
    }
    panic!("the save gave no result")
}

fn save(app: &mut OpenCADStudio, path: &Path, purpose: SavePurpose) -> SaveOutcome {
    let i = app.active_tab;
    let version = app.tabs[i].scene.session.document.version;
    finished(app.queue_native_save(
        i,
        crate::app::NativeSave {
            path: path.to_path_buf(),
            version,
            purpose,
            continuation: SaveContinuation::None,
            set_current_path: purpose != SavePurpose::Manual,
            check_external_change: false,
        },
    ))
}

fn autosave(app: &mut OpenCADStudio) -> SaveOutcome {
    finished(app.on_autosave())
}

#[test]
fn a_failed_save_as_keeps_the_path_the_edited_mark_and_the_recovery_copy() {
    let scratch = Scratch::new("save-as");
    let (mut app, drawing) = app_with_saved_drawing(&scratch);
    let i = app.active_tab;
    let copy = app.autosave_target(i);
    let autosaved = autosave(&mut app);
    let _ = app.on_save_finished(autosaved);
    assert!(copy.is_file(), "the autosave wrote the recovery copy");
    let before = std::fs::read(&drawing).unwrap();

    let missing = scratch.0.join("no-such-folder").join("plan.dxf");
    let failed = save(&mut app, &missing, SavePurpose::SaveAs);
    assert!(failed.result.is_err());
    let _ = app.on_save_finished(failed);

    let error = app.command_line.last_error.as_deref().unwrap_or_default();
    assert!(error.starts_with("Save failed"), "{error}");
    assert!(app.tabs[i].dirty, "the drawing is still edited");
    assert_eq!(app.tabs[i].current_path.as_deref(), Some(drawing.as_path()));
    assert!(copy.is_file(), "the recovery copy stays");
    assert_eq!(std::fs::read(&drawing).unwrap(), before);

    // The session continues: the next save writes the drawing.
    let saved = save(&mut app, &drawing, SavePurpose::Manual);
    assert!(saved.result.is_ok(), "{:?}", saved.result);
    let _ = app.on_save_finished(saved);
    assert!(!app.tabs[i].dirty);
    assert!(!copy.exists(), "a saved drawing has no recovery copy");
}

#[test]
fn the_recovery_copy_has_the_format_of_the_drawing() {
    for ext in ["dwg", "dxf", "ifccad"] {
        let scratch = Scratch::new(ext);
        let (mut app, _) = app_with_drawing_saved_as(&scratch, ext);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
        let copy = app.autosave_target(app.active_tab);
        let autosaved = autosave(&mut app);
        assert!(autosaved.result.is_ok(), "{ext}: {:?}", autosaved.result);

        assert_eq!(crate::io::sniff_dwg_or_dxf(&copy), ext);
        let recovered = crate::io::load_file(&copy).unwrap();
        let circles = recovered
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Circle(_)));
        assert_eq!(circles.count(), 1, "{ext}");

        // After a crash the user opens the copy: Save As offers the format of
        // the drawing, and the copy of the copy keeps it too.
        let kept = scratch.0.join(format!("plan.{ext}.ocs-recovered.sv$"));
        std::fs::rename(&copy, &kept).unwrap();
        drop(app);
        let mut app = OpenCADStudio::new_for_test();
        app.prefs.save_file_path = scratch.0.join("recovery").to_string_lossy().into_owned();
        let task = app.update(Message::FileOpen(FileOpenMsg::OpenRecent(kept.clone())));
        app.drive_headless_task(task).unwrap();
        let i = app.active_tab;
        assert_eq!(app.tabs[i].current_path.as_deref(), Some(kept.as_path()));
        assert!(app.tabs[i].recovery_save_as_required, "{ext}");
        let _ = app.open_save_dialog_window(i);
        let format = app.save_dialog.save_dialog_format.clone();
        assert_eq!(crate::io::parse_save_format(&format).0, ext, "{format}");
        assert!(app.save_dialog.save_dialog_filename.ends_with(&format!("_recovered.{ext}")));

        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 8,8 2"}"#);
        let copy = app.autosave_target(i);
        let autosaved = autosave(&mut app);
        assert!(autosaved.result.is_ok(), "{ext}: {:?}", autosaved.result);
        assert_eq!(crate::io::sniff_dwg_or_dxf(&copy), ext);
    }
}

fn alignments(app: &OpenCADStudio) -> usize {
    alignments_of(&app.tabs[app.active_tab].scene.session.document)
}

fn alignments_of(document: &document::Document) -> usize {
    document
        .entities()
        .filter(|entity| crate::entities::civil::civil_class(entity) == Some("AECC_ALIGNMENT"))
        .count()
}

/// A DXF in the version of the drawing holds an alignment, and one of 2000
/// has no place for it.
#[test]
fn a_save_as_an_older_dxf_asks_before_it_drops_a_civil_object() {
    let scratch = Scratch::new("dxf-alignment");
    let (mut app, drawing) = app_with_saved_drawing(&scratch);
    add_alignment(&mut app);
    let i = app.active_tab;
    let own = app.tabs[i].scene.session.document.version;
    assert_eq!(app.conversion_losses_to_confirm(i, "dxf", own), None);
    let source = scratch.0.join("source.dwg");
    crate::io::save(&app.tabs[i].scene.session.document, &source).unwrap();
    let version = document::DxfVersion::AC1015;
    let before = std::fs::read(&drawing).unwrap();
    let copy = scratch.0.join("copy.dxf");

    for (path, purpose) in [
        (drawing.clone(), SavePurpose::Manual),
        (copy.clone(), SavePurpose::SaveAs),
    ] {
        let none = SaveContinuation::None;
        let task = app.queue_native_save(
            i,
            crate::app::NativeSave {
                path,
                version,
                purpose,
                continuation: none,
                set_current_path: true,
                check_external_change: false,
            },
        );
        app.drive_headless_task(task).unwrap();
        assert_eq!(app.active_modal, Some(ModalKind::ConversionLoss));
        let losses = &app.save_warnings.conversion_losses;
        assert!(losses.iter().any(|loss| loss.contains("AECC_ALIGNMENT")), "{losses:?}");
        assert!(app.tabs[i].dirty);
    }
    assert_eq!(std::fs::read(&drawing).unwrap(), before);
    assert!(!copy.exists());

    let request = serde_json::json!({ "path": copy.to_string_lossy(), "target_version": "2000" });
    let refused = app.save_verified_request(&request).unwrap_err();
    assert_eq!(refused["code"], "lossy_conversion_not_acknowledged", "{refused}");
    assert!(!copy.exists());

    let task = app.on_conversion_loss_proceed();
    app.drive_headless_task(task).unwrap();
    assert!(copy.exists());

    let scripted = scratch.0.join("scripted.dxf");
    let line = format!("SAVEAS 2000 {}", scripted.display());
    app.automation_op(&serde_json::json!({ "op": "run", "cmd": line }).to_string());
    assert!(scripted.exists());
    let said = app.command_line.history_plain_text();
    assert!(said.contains("scripted.dxf would lose 1 AECC_ALIGNMENT object(s)"), "{said}");

    let exported = scratch.0.join("exported.dxf");
    let export = |allow| {
        crate::app::automation::export_headless(&source, &exported, Some("2000"), allow)
    };
    assert_eq!(export(false), 3);
    assert!(!exported.exists());
    assert_eq!(export(true), 0);
    assert!(exported.exists());
}

/// A DXF can carry a record of another program as a binary proxy. A second
/// save to a pre-2007 DXF keeps the record but loses its separate string
/// stream. The proxies here are those of an alignment, as the file holds
/// them: opening the drawing takes them back.
#[test]
fn downsaving_a_reopened_dxf_warns_about_proxy_text() {
    use document::DxfVersion;

    let scratch = Scratch::new("dxf-proxy-text");
    let (mut original, drawing) = app_with_saved_drawing(&scratch);
    add_alignment(&mut original);
    let doc = &original.tabs[original.active_tab].scene.session.document;
    crate::io::save_as_version(doc, &drawing, DxfVersion::AC1032).unwrap();
    drop(original);

    let mut app = OpenCADStudio::new_for_test();
    let task = app.update(Message::FileOpen(FileOpenMsg::OpenRecent(drawing.clone())));
    app.drive_headless_task(task).unwrap();
    let i = app.active_tab;
    assert_eq!(app.tabs[i].current_path.as_deref(), Some(drawing.as_path()));
    let older = DxfVersion::AC1018;
    assert_eq!(alignments(&app), 1, "opened as an alignment");
    let lost = ocs_save::records_lost_in_dxf(&app.tabs[i].scene.session.document, older);
    assert!(lost.iter().any(|(name, _)| *name == "AECC_ALIGNMENT"), "{lost:?}");
    let as_filed = document::DxfReader::from_file(&drawing).unwrap().read().unwrap();
    app.tabs[i].scene.session.document = as_filed;
    let doc = &app.tabs[i].scene.session.document;
    assert!(ocs_save::records_lost_in_dxf(doc, older).is_empty());
    assert_eq!(app.conversion_losses_to_confirm(i, "dxf", DxfVersion::AC1021), None);
    assert_eq!(crate::io::dropped_on_save_count(doc, DxfVersion::AC1032, true), 0);
    let count = crate::io::dropped_on_save_count(doc, older, true);
    assert!(count > 0, "the reopened proxies contain text");

    let target = scratch.0.join("older.dxf");
    let task = app.queue_native_save(
        i,
        crate::app::NativeSave {
            path: target.clone(),
            version: older,
            purpose: SavePurpose::SaveAs,
            continuation: SaveContinuation::None,
            set_current_path: true,
            check_external_change: false,
        },
    );
    app.drive_headless_task(task).unwrap();
    assert_eq!(app.active_modal, Some(ModalKind::ConversionLoss));
    let losses = &app.save_warnings.conversion_losses;
    assert!(losses.iter().any(|line| line.contains("proxy")), "{losses:?}");
    assert!(!target.exists());

    let request = serde_json::json!({ "path": target.to_string_lossy(), "target_version": "2004" });
    let refused = app.save_verified_request(&request).unwrap_err();
    assert_eq!(refused["code"], "lossy_conversion_not_acknowledged", "{refused}");
    assert_eq!(refused["dropped_on_save"], count);
    assert!(!target.exists());

    let export = |allow| {
        crate::app::automation::export_headless(&drawing, &target, Some("2004"), allow)
    };
    assert_eq!(export(false), 3);
    assert!(!target.exists());
    assert_eq!(export(true), 0);
    let saved = crate::io::load_file(&target).unwrap();
    assert_eq!(saved.version, older);
    assert_eq!(crate::io::dropped_on_save_count(&saved, older, true), 0);
}

/// The R12 file `plan.<ext>`, opened and given a view template.
fn app_with_template_in_r12(scratch: &Scratch, ext: &str) -> (OpenCADStudio, PathBuf) {
    use document::types::Vector3;
    let r12 = document::DxfVersion::AC1009;
    let drawing = scratch.0.join("plan").with_extension(ext);
    let mut source = document::Document::new();
    let line = document::entities::Line::from_points(Vector3::ZERO, Vector3::new(5.0, 0.0, 0.0));
    source.add_entity(document::EntityType::Line(line)).unwrap();
    if ext == "dxf" {
        crate::io::set_dxf_save_options(&drawing, r12_options());
    }
    crate::io::save_as_version(&source, &drawing, r12).unwrap();

    let mut app = OpenCADStudio::new_for_test();
    let task = app.update(Message::FileOpen(FileOpenMsg::OpenRecent(drawing.clone())));
    app.drive_headless_task(task).unwrap();
    let i = app.active_tab;
    assert_eq!(app.tabs[i].current_path.as_deref(), Some(drawing.as_path()));
    let document = &mut app.tabs[i].scene.session.document;
    assert_eq!(document.version, r12);
    let template = ocs_session::view_templates::ViewTemplate {
        id: 7,
        name: "Plan".into(),
        ..Default::default()
    };
    ocs_session::view_templates::store(document, &[template]);
    app.tabs[i].dirty = true;
    (app, drawing)
}

fn r12_options() -> crate::io::DxfSaveOptions {
    crate::io::DxfSaveOptions {
        version: Some(document::DxfVersion::AC1009),
        ..Default::default()
    }
}

const TEMPLATES_LOST: &str = "view templates (R12 files cannot store them)";

#[test]
fn a_save_of_an_r12_dwg_asks_before_it_drops_the_view_templates() {
    let scratch = Scratch::new("r12-templates");
    let (mut app, drawing) = app_with_template_in_r12(&scratch, "dwg");
    let before = std::fs::read(&drawing).unwrap();

    let _ = app.on_save_file();
    assert_eq!(app.active_modal, Some(ModalKind::ConversionLoss));
    assert_eq!(app.save_warnings.conversion_losses, [TEMPLATES_LOST]);
    assert_eq!(std::fs::read(&drawing).unwrap(), before);

    let copy = scratch.0.join("copy.dwg");
    let request = serde_json::json!({ "path": copy.to_string_lossy() });
    let refused = app.save_verified_request(&request).unwrap_err();
    assert_eq!(
        refused["code"], "lossy_conversion_not_acknowledged",
        "{refused}"
    );
    assert_eq!(
        refused["dropped_records"][0]["type"], "view templates",
        "{refused}"
    );
    assert!(!copy.exists());

    let task = app.on_conversion_loss_proceed();
    app.drive_headless_task(task).unwrap();
    let saved = std::fs::read(&drawing).unwrap();
    assert!(
        saved.starts_with(b"AC1009"),
        "{}",
        app.command_line.history_plain_text()
    );
}

/// Without the version option the DXF is written as R13, which keeps them.
#[test]
fn a_dxf_asks_about_the_view_templates_only_when_it_is_written_as_r12() {
    let scratch = Scratch::new("r12-templates-dxf");
    let (mut app, drawing) = app_with_template_in_r12(&scratch, "dxf");
    let task = app.on_save_file();
    assert_eq!(app.active_modal, None);
    app.drive_headless_task(task).unwrap();
    let kept = crate::io::load_file(&drawing).unwrap();
    assert!(ocs_session::view_templates::has_templates(&kept));

    let r12 = document::DxfVersion::AC1009;
    let i = app.active_tab;
    let asked = scratch.0.join("asked.dxf");
    crate::io::set_dxf_save_options(&asked, r12_options());
    let none = SaveContinuation::None;
    let _ = app.queue_native_save(
        i,
        crate::app::NativeSave {
            path: asked.clone(),
            version: r12,
            purpose: SavePurpose::SaveAs,
            continuation: none,
            set_current_path: true,
            check_external_change: false,
        },
    );
    assert_eq!(app.active_modal, Some(ModalKind::ConversionLoss));
    assert_eq!(app.save_warnings.conversion_losses, [TEMPLATES_LOST]);
    assert!(!asked.exists());

    let scripted = scratch.0.join("scripted.dxf");
    crate::io::set_dxf_save_options(&scripted, r12_options());
    app.save_tab_unattended(i, scripted.clone(), r12, false)
        .unwrap();
    let said = app.command_line.history_plain_text();
    assert!(
        said.contains(&format!("scripted.dxf would lose {TEMPLATES_LOST}")),
        "{said}"
    );
}

/// An alignment is a DWG object: IFCCAD cannot store it, and a DXF carries it
/// as a proxy that a DWG turns back into it.
#[test]
fn a_recovery_copy_keeps_what_the_format_of_the_drawing_cannot() {
    for ext in ["ifccad", "dxf"] {
        let scratch = Scratch::new(&format!("alignment-{ext}"));
        let (saved, drawing) = app_with_drawing_saved_as(&scratch, ext);
        drop(saved);
        let mut app = OpenCADStudio::new_for_test();
        app.prefs.save_file_path = scratch.0.join("recovery").to_string_lossy().into_owned();
        let task = app.update(Message::FileOpen(FileOpenMsg::OpenRecent(drawing.clone())));
        app.drive_headless_task(task).unwrap();
        let i = app.active_tab;
        assert_eq!(app.tabs[i].current_path.as_deref(), Some(drawing.as_path()));
        add_alignment(&mut app);

        let copy = app.autosave_target(i);
        let autosaved = autosave(&mut app);
        assert!(autosaved.result.is_ok(), "{ext}: {:?}", autosaved.result);
        if ext == "dxf" {
            assert_eq!(crate::io::sniff_dwg_or_dxf(&copy), "dxf");
            let back = scratch.0.join("back.dwg");
            crate::io::save(&crate::io::load_file(&copy).unwrap(), &back).unwrap();
            assert_eq!(alignments_of(&crate::io::load_file(&back).unwrap()), 1);
            continue;
        }
        assert_eq!(crate::io::sniff_dwg_or_dxf(&copy), "dwg", "{ext}");

        // The program ends without a save; the user opens the copy.
        let name = copy.file_name().unwrap().to_string_lossy().into_owned();
        let kept = copy.with_file_name(name.replace(".ocs-autosave.", ".ocs-recovered."));
        std::fs::rename(&copy, &kept).unwrap();
        drop(app);
        let mut app = OpenCADStudio::new_for_test();
        app.prefs.save_file_path = scratch.0.join("recovery").to_string_lossy().into_owned();
        let task = app.update(Message::FileOpen(FileOpenMsg::OpenRecent(kept)));
        app.drive_headless_task(task).unwrap();
        assert_eq!(alignments(&app), 1, "{ext}: the alignment is still there");

        // The drawing keeps its own format, and the save to it asks first.
        let i = app.active_tab;
        let _ = app.open_save_dialog_window(i);
        let format = app.save_dialog.save_dialog_format.clone();
        assert_eq!(crate::io::parse_save_format(&format).0, ext, "{format}");
        if ext == "ifccad" {
            let target = scratch.0.join("recovered.ifccad");
            let version = app.tabs[i].scene.session.document.version;
            let task = app.queue_native_save(
                i,
                crate::app::NativeSave {
                    path: target.clone(),
                    version,
                    purpose: SavePurpose::SaveAs,
                    continuation: SaveContinuation::None,
                    set_current_path: true,
                    check_external_change: false,
                },
            );
            app.drive_headless_task(task).unwrap();
            assert_eq!(app.active_modal, Some(ModalKind::ConversionLoss));
            assert!(!app.save_warnings.conversion_losses.is_empty());
            assert!(!target.exists());
        }
    }
}

#[test]
fn a_failed_autosave_is_reported_and_the_next_one_writes_the_copy() {
    let scratch = Scratch::new("autosave");
    let (mut app, drawing) = app_with_saved_drawing(&scratch);
    let i = app.active_tab;
    let before = std::fs::read(&drawing).unwrap();
    let folder = std::mem::take(&mut app.prefs.save_file_path);
    // The recovery folder is a file: no copy can be written.
    let blocked = scratch.0.join("blocked");
    std::fs::write(&blocked, b"not a folder").unwrap();
    app.prefs.save_file_path = blocked.to_string_lossy().into_owned();

    let failed = autosave(&mut app);
    assert!(failed.result.is_err());
    let _ = app.on_save_finished(failed);

    let error = app.command_line.last_error.as_deref().unwrap_or_default();
    assert!(error.starts_with("Save failed"), "{error}");
    assert!(app.tabs[i].dirty, "the drawing is still edited");
    assert_eq!(std::fs::read(&drawing).unwrap(), before);

    app.prefs.save_file_path = folder;
    let autosaved = autosave(&mut app);
    assert!(autosaved.result.is_ok(), "{:?}", autosaved.result);
    let _ = app.on_save_finished(autosaved);
    assert!(app.autosave_target(i).is_file());
}

/// The recovery copy lies in its own folder, and a picture beside the
/// drawing is still found from there.
#[test]
fn a_recovery_copy_finds_the_picture_beside_the_drawing() {
    use document::objects::{ImageDefinition, ObjectType};
    let scratch = Scratch::new("autosave-picture");
    let (mut app, drawing) = app_with_drawing_saved_as(&scratch, "dwg");
    let picture = drawing.with_file_name("pictures").join("tile.png");
    std::fs::create_dir_all(picture.parent().unwrap()).unwrap();
    std::fs::write(&picture, b"a picture").unwrap();
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    let handle = document.allocate_handle();
    let mut definition = ImageDefinition::with_dimensions("pictures/tile.png", 8, 8);
    definition.handle = handle;
    document.objects.insert(handle, ObjectType::ImageDefinition(definition));

    let autosaved = autosave(&mut app);
    let _ = app.on_save_finished(autosaved);

    let copy = app.autosave_target(i);
    let stored = |document: &document::Document| {
        document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::ImageDefinition(definition) => Some(definition.file_name.replace('\\', "/")),
                _ => None,
            })
            .expect("the picture is in the drawing")
    };
    let recovered = stored(&crate::io::load_file(&copy).unwrap());
    assert!(copy.with_file_name(&recovered).is_file(), "{recovered}");
    assert_eq!(stored(&app.tabs[i].scene.session.document), "pictures/tile.png");
}

#[test]
fn the_copy_of_an_ended_session_is_moved_aside_and_reported() {
    let scratch = Scratch::new("ended-session");
    let folder = scratch.0.join("recovery");
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.prefs.save_file_path = folder.to_string_lossy().into_owned();
    // The copy of the ended session is empty: the move does not read it.
    let ended = "OpenCADStudio_Drawing1_ended_3.sv$";
    let running = format!("OpenCADStudio_Drawing1_{}_3.sv$", super::autosave_session());
    let other = "notes.txt";
    std::fs::write(folder.join(ended), b"").unwrap();
    std::fs::write(folder.join(&running), b"copy").unwrap();
    std::fs::write(folder.join(other), b"notes").unwrap();

    app.recover_ended_session_autosaves();

    let kept = "OpenCADStudio_Drawing1_ended_3.ocs-recovered.sv$";
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut expected = vec![kept.to_string(), running, other.to_string()];
    expected.sort();
    assert_eq!(names, expected);
    assert!(
        app.command_line.history_plain_text().contains(kept),
        "the command line names the copy"
    );

    // A second start leaves the moved copy as it is.
    app.recover_ended_session_autosaves();
    assert!(folder.join(kept).is_file());
}

/// An app with one edited drawing that has no file yet.
fn app_with_untitled_drawing(scratch: &Scratch) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.prefs.save_file_path = scratch.0.join("recovery").to_string_lossy().into_owned();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = app.tabs.len() - 1;
    app.tabs[app.active_tab].dirty = true;
    app
}

/// The answer of the system save dialog: the save goes to `folder`, with
/// the name and format that the app suggested.
fn save_dialog_answer(app: &mut OpenCADStudio, folder: &Path) -> SaveOutcome {
    let path = folder.join(&app.save_dialog.save_dialog_filename);
    finished(app.on_save_dialog_path_picked(Some(path)))
}

/// The system dialog of some Linux desktops gives a typed name back as it is.
#[test]
fn a_name_typed_without_an_extension_gets_the_one_of_the_format() {
    let scratch = Scratch::new("typed-name");
    let mut app = app_with_untitled_drawing(&scratch);
    let i = app.active_tab;
    for (typed, written) in [("square", "square.dwg"), ("square 1.5", "square 1.5.dwg")] {
        let _ = app.open_save_dialog_window(i);
        app.save_dialog.save_dialog_format = "DWG 2018".to_string();
        let saved = finished(app.on_save_dialog_path_picked(Some(scratch.0.join(typed))));
        assert!(saved.result.is_ok(), "{typed}: {:?}", saved.result);
        let _ = app.on_save_finished(saved);
        assert!(scratch.0.join(written).is_file(), "{typed}");
        assert_eq!(app.tabs[i].current_path, Some(scratch.0.join(written)));
    }

    // A drawing of that name is not replaced: the dialog did not ask about it.
    let other = scratch.0.join("other.dwg");
    std::fs::write(&other, b"other drawing").unwrap();
    let _ = app.open_save_dialog_window(i);
    app.save_dialog.save_dialog_format = "DWG 2018".to_string();
    let _ = app.on_save_dialog_path_picked(Some(scratch.0.join("other")));
    assert_eq!(std::fs::read(&other).unwrap(), b"other drawing");
    assert_eq!(app.active_modal, Some(ModalKind::SaveDialog), "Save As asks again");
}

fn has_tab(app: &OpenCADStudio, id: u64) -> bool {
    app.tabs.iter().any(|tab| tab.id == id)
}

/// Runs `step` until it gives a value, for at most 2 s. A child process
/// that another test starts holds a copy of the open files of the test
/// process for a moment, so a released lock can stay taken for some
/// milliseconds (up to 11 ms in the runs tried).
fn when_the_lock_is_free<T>(mut step: impl FnMut() -> Option<T>) -> T {
    let started = std::time::Instant::now();
    loop {
        if let Some(value) = step() {
            return value;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "the lock stays taken"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Ctrl+S that fails for any reason asks what to do, not only for a file in
/// use (#6381).
#[test]
fn a_failed_plain_save_opens_a_window() {
    let scratch = Scratch::new("plain-save");
    let mut app = app_with_untitled_drawing(&scratch);
    let i = app.active_tab;
    let failed = crate::app::SaveOutcome {
        continuation: crate::app::SaveContinuation::None,
        ..{
            let _ = app.update(Message::Tab(TabMsg::Close(app.tabs[i].id)));
            let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Save));
            save_dialog_answer(&mut app, &scratch.0.join("no-such-folder"))
        }
    };
    app.pending.pending_close = None;
    let _ = app.on_save_finished(failed);
    assert_eq!(app.active_modal, Some(ModalKind::FileInUse));
    assert!(!app.pending.pending_save_failure.as_ref().unwrap().in_use);
    assert!(app.pending.pending_close.is_none());
}

#[test]
fn a_failed_save_from_the_close_prompt_keeps_the_drawing_open_and_asks_again() {
    let scratch = Scratch::new("close-prompt");
    let mut app = app_with_untitled_drawing(&scratch);
    let i = app.active_tab;
    let id = app.tabs[i].id;
    let _ = app.update(Message::Tab(TabMsg::Close(id)));
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));

    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Save));
    assert_ne!(app.active_modal, Some(ModalKind::Unsaved));
    let failed = save_dialog_answer(&mut app, &scratch.0.join("no-such-folder"));
    assert!(failed.result.is_err());
    let _ = app.on_save_finished(failed);

    let error = app.command_line.last_error.as_deref().unwrap_or_default();
    assert!(error.starts_with("Save failed"), "{error}");
    assert!(has_tab(&app, id), "the drawing stays open");
    assert!(app.tabs[i].dirty, "the drawing is still edited");
    assert_eq!(app.tabs[i].current_path, None);
    assert!(matches!(app.pending.pending_close, Some(PendingClose::Tab(tab)) if tab == id));
    assert_eq!(
        app.active_modal,
        Some(ModalKind::Unsaved),
        "the prompt asks again"
    );

    // The second answer saves the drawing and closes it.
    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Save));
    let saved = save_dialog_answer(&mut app, &scratch.0);
    assert!(saved.result.is_ok(), "{:?}", saved.result);
    let drawing = saved.path.clone();
    let _ = app.on_save_finished(saved);
    assert!(drawing.is_file());
    assert!(!has_tab(&app, id), "the saved drawing closes");
    assert!(app.pending.pending_close.is_none());
}

#[test]
fn a_failed_save_at_quit_keeps_the_app_open_and_asks_again() {
    let scratch = Scratch::new("quit");
    let mut app = app_with_untitled_drawing(&scratch);
    let i = app.active_tab;
    let _ = app.request_quit_with_block_edits();
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));

    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Save));
    let failed = save_dialog_answer(&mut app, &scratch.0.join("no-such-folder"));
    assert!(failed.result.is_err());
    let _ = app.on_save_finished(failed);

    let error = app.command_line.last_error.as_deref().unwrap_or_default();
    assert!(error.starts_with("Save failed"), "{error}");
    assert!(!app.lifecycle.exit_requested, "the app does not quit");
    assert!(app.tabs[i].dirty, "the drawing is still edited");
    assert!(matches!(app.pending.pending_close, Some(PendingClose::Quit)));
    assert_eq!(
        app.active_modal,
        Some(ModalKind::Unsaved),
        "the prompt asks again"
    );

    // The second answer saves the drawing, and the app quits.
    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Save));
    let saved = save_dialog_answer(&mut app, &scratch.0);
    assert!(saved.result.is_ok(), "{:?}", saved.result);
    let drawing = saved.path.clone();
    let _ = app.on_save_finished(saved);
    assert!(drawing.is_file());
    assert!(app.lifecycle.exit_requested);
}

#[test]
fn a_drawing_in_use_at_close_stays_open_until_its_save_succeeds() {
    let scratch = Scratch::new("in-use");
    let (mut app, drawing) = app_with_saved_drawing(&scratch);
    let i = app.active_tab;
    let id = app.tabs[i].id;
    let before = std::fs::read(&drawing).unwrap();
    // Another editor holds the lock of the drawing, as at an open that
    // finds the lock taken.
    app.tabs[i].edit_lease = None;
    let other_editor =
        when_the_lock_is_free(|| crate::io::edit_lock::EditLease::acquire(&drawing).ok());
    app.tabs[i].edit_lock_conflict = true;

    let _ = app.update(Message::Tab(TabMsg::Close(id)));
    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Save));
    assert_eq!(app.active_modal, Some(ModalKind::FileInUse));
    let error = app.command_line.last_error.as_deref().unwrap_or_default();
    assert!(error.starts_with("Unable to save"), "{error}");

    // Cancel: the drawing stays open and edited, and its file does not
    // change.
    let _ = app.update(Message::Save(SaveMsg::FileInUseCancel));
    assert_eq!(app.active_modal, None);
    assert!(has_tab(&app, id));
    assert!(app.tabs[i].dirty);
    assert_eq!(std::fs::read(&drawing).unwrap(), before);

    // The next close asks again. The other editor closes the drawing, and
    // Retry saves it and closes the tab.
    let _ = app.update(Message::Tab(TabMsg::Close(id)));
    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Save));
    assert_eq!(app.active_modal, Some(ModalKind::FileInUse));
    assert!(has_tab(&app, id));
    drop(other_editor);
    let saved = when_the_lock_is_free(|| {
        let retry = app.update(Message::Save(SaveMsg::FileInUseRetry));
        (app.active_modal != Some(ModalKind::FileInUse)).then(|| finished(retry))
    });
    assert!(saved.result.is_ok(), "{:?}", saved.result);
    let _ = app.on_save_finished(saved);
    assert!(!has_tab(&app, id), "the saved drawing closes");
    assert_ne!(std::fs::read(&drawing).unwrap(), before);
}

/// The other program closed the drawing: a plain save takes the lock and
/// saves. When that program had saved it first, the message says so and not
/// that somebody still has it (#6439).
#[test]
fn a_save_after_the_other_editor_closed_the_drawing_takes_its_lock() {
    let scratch = Scratch::new("closed-elsewhere");
    let (mut app, drawing) = app_with_saved_drawing(&scratch);
    let i = app.active_tab;
    let version = app.tabs[i].scene.session.document.version;
    app.tabs[i].edit_lease = None;
    app.tabs[i].edit_lock_conflict = true;
    // Nobody has it any more; a process started by another test may still
    // hold the handle it inherited for a moment.
    when_the_lock_is_free(|| {
        app.save_tab_synchronously_protected_as(i, drawing.clone(), version, true, false).ok()
    });
    assert!(!app.tabs[i].edit_lock_conflict);

    app.tabs[i].edit_lease = None;
    let mut bytes = std::fs::read(&drawing).unwrap();
    bytes.extend_from_slice(b"saved elsewhere");
    std::fs::write(&drawing, &bytes).unwrap();
    when_the_lock_is_free(|| {
        app.tabs[i].edit_lock_conflict = true;
        let error = app
            .save_tab_synchronously_protected_as(i, drawing.clone(), version, true, false)
            .expect_err("the other program's work is not overwritten")
            .to_string();
        (!error.contains("lock")).then_some(())
    });
    assert_eq!(std::fs::read(&drawing).unwrap(), bytes);
}

#[test]
fn a_drawing_changed_outside_at_quit_is_kept_until_the_user_overwrites_it() {
    let scratch = Scratch::new("changed-outside");
    let (mut app, drawing) = app_with_saved_drawing(&scratch);
    let i = app.active_tab;
    // Windows refuses a write to the drawing while the app holds it open.
    #[cfg(target_os = "windows")]
    let _ = app.tabs[i].edit_lease.take();
    let outside = b"changed by another program";
    std::fs::write(&drawing, outside).unwrap();

    let _ = app.request_quit_with_block_edits();
    let failed = finished(app.update(Message::UnsavedDialog(UnsavedDialogMsg::Save)));
    assert!(failed.result.is_err());
    let _ = app.on_save_finished(failed);
    assert_eq!(app.active_modal, Some(ModalKind::ExternalChange));
    let error = app.command_line.last_error.as_deref().unwrap_or_default();
    assert!(error.starts_with("Save stopped"), "{error}");

    // Cancel: the app stays open, and the other program's file stays.
    let _ = app.update(Message::ExternalChange(ExternalChangeMsg::Cancel));
    assert_eq!(app.active_modal, None);
    assert!(!app.lifecycle.exit_requested, "the app does not quit");
    assert!(app.tabs[i].dirty);
    assert_eq!(std::fs::read(&drawing).unwrap(), outside);

    // The next quit asks again. Overwrite saves the drawing, and the app
    // quits.
    let _ = app.request_quit_with_block_edits();
    let failed = finished(app.update(Message::UnsavedDialog(UnsavedDialogMsg::Save)));
    let _ = app.on_save_finished(failed);
    assert_eq!(app.active_modal, Some(ModalKind::ExternalChange));
    assert!(!app.lifecycle.exit_requested);
    let saved = finished(app.update(Message::ExternalChange(ExternalChangeMsg::Overwrite)));
    assert!(saved.result.is_ok(), "{:?}", saved.result);
    let _ = app.on_save_finished(saved);
    assert!(app.lifecycle.exit_requested);
    assert_ne!(std::fs::read(&drawing).unwrap(), outside);
}

/// Starts an autosave of every edited drawing and returns its task, not
/// yet run: the autosave runs until the task is given to `finished`.
fn autosave_running(app: &mut OpenCADStudio) -> iced::Task<Message> {
    let task = app.on_autosave();
    assert!(!app.file_jobs.active_save_jobs.is_empty(), "the autosave runs");
    task
}

/// Ends the autosave of `task` and returns the save that waited for it.
fn waiting_save(app: &mut OpenCADStudio, autosave: iced::Task<Message>) -> SaveOutcome {
    let autosaved = finished(autosave);
    assert_eq!(autosaved.purpose, SavePurpose::Autosave);
    finished(app.on_save_finished(autosaved))
}

#[test]
fn a_save_during_an_autosave_writes_the_drawing_after_it() {
    let scratch = Scratch::new("save-during-autosave");
    let (mut app, drawing) = app_with_saved_drawing(&scratch);
    let i = app.active_tab;
    let autosave = autosave_running(&mut app);

    let version = app.tabs[i].scene.session.document.version;
    let refused = app.queue_native_save(
        i,
        crate::app::NativeSave {
            path: drawing.clone(),
            version,
            purpose: SavePurpose::Manual,
            continuation: SaveContinuation::None,
            set_current_path: false,
            check_external_change: false,
        },
    );
    assert!(iced_runtime::task::into_stream(refused).is_none());

    let saved = waiting_save(&mut app, autosave);
    assert_eq!(saved.purpose, SavePurpose::Manual);
    assert_eq!(saved.path, drawing);
    assert!(saved.result.is_ok(), "{:?}", saved.result);
    let _ = app.on_save_finished(saved);
    assert!(!app.tabs[i].dirty);
}

#[test]
fn a_close_prompt_save_during_an_autosave_closes_the_drawing_after_it() {
    let scratch = Scratch::new("close-during-autosave");
    let (mut app, drawing) = app_with_saved_drawing(&scratch);
    let id = app.tabs[app.active_tab].id;
    let autosave = autosave_running(&mut app);
    let _ = app.update(Message::Tab(TabMsg::Close(id)));
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));

    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Save));
    assert_ne!(app.active_modal, Some(ModalKind::Unsaved));

    let saved = waiting_save(&mut app, autosave);
    assert_eq!(saved.path, drawing);
    assert!(saved.result.is_ok(), "{:?}", saved.result);
    let _ = app.on_save_finished(saved);
    assert!(!has_tab(&app, id), "the saved drawing closes");
}

#[test]
fn a_save_at_quit_during_an_autosave_quits_after_it() {
    let scratch = Scratch::new("quit-during-autosave");
    let (mut app, drawing) = app_with_saved_drawing(&scratch);
    let autosave = autosave_running(&mut app);
    let _ = app.request_quit_with_block_edits();
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));

    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Save));
    // The list of drawings stays up while it saves, its choices locked.
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
    assert!(app.pending.quit_list.applying);
    assert!(!app.lifecycle.exit_requested);

    let saved = waiting_save(&mut app, autosave);
    assert_eq!(saved.path, drawing);
    assert!(saved.result.is_ok(), "{:?}", saved.result);
    let _ = app.on_save_finished(saved);
    assert!(app.lifecycle.exit_requested);
}

/// A save that waits for a save of the same drawing has nothing to add:
/// it is refused, as before.
#[test]
fn a_save_during_a_save_of_the_same_drawing_is_refused() {
    let scratch = Scratch::new("save-during-save");
    let (mut app, drawing) = app_with_saved_drawing(&scratch);
    let i = app.active_tab;
    let version = app.tabs[i].scene.session.document.version;
    let save = |app: &mut OpenCADStudio| {
        app.queue_native_save(
            i,
            crate::app::NativeSave {
                path: drawing.clone(),
                version,
                purpose: SavePurpose::Manual,
                continuation: SaveContinuation::None,
                set_current_path: false,
                check_external_change: false,
            },
        )
    };
    let first = save(&mut app);
    let refused = save(&mut app);
    assert!(iced_runtime::task::into_stream(refused).is_none());
    let last = app
        .command_line
        .history
        .last()
        .map(|entry| entry.text.as_str());
    assert!(
        last.is_some_and(|text| text.contains("Save already running for this drawing.")),
        "{last:?}"
    );
    assert!(finished(first).result.is_ok());
}

// ── The list of drawings at quit ──

use crate::ui::window::close_drawings::State;

/// An app with two edited drawings saved at `a.dxf` and `b.dxf`, and one
/// saved drawing `c.dxf` with no changes. Gives the paths and the tab ids.
fn app_with_three_drawings(scratch: &Scratch) -> (OpenCADStudio, Vec<PathBuf>, Vec<u64>) {
    let mut app = OpenCADStudio::new_for_test();
    app.prefs.save_file_path = scratch.0.join("recovery").to_string_lossy().into_owned();
    // Only the three drawings of the test are open.
    app.tabs.retain(|tab| tab.is_start);
    let (mut paths, mut ids) = (Vec::new(), Vec::new());
    for (n, name) in ["a.dxf", "b.dxf", "c.dxf"].into_iter().enumerate() {
        app.tabs
            .push(crate::app::tab_document::DocumentTab::new_drawing(n + 11));
        app.active_tab = app.tabs.len() - 1;
        let path = scratch.0.join(name);
        let saved = save(&mut app, &path, SavePurpose::SaveAs);
        assert!(saved.result.is_ok(), "{:?}", saved.result);
        let _ = app.on_save_finished(saved);
        app.tabs[app.active_tab].dirty = name != "c.dxf";
        paths.push(path);
        ids.push(app.tabs[app.active_tab].id);
    }
    (app, paths, ids)
}

fn tab_of(app: &OpenCADStudio, id: u64) -> usize {
    app.tabs.iter().position(|tab| tab.id == id).unwrap()
}

fn states(app: &OpenCADStudio) -> Vec<State> {
    app.quit_list_lines().iter().map(|line| line.state).collect()
}

fn add_line(app: &mut OpenCADStudio, id: u64) {
    use document::entities::Line;
    use document::types::Vector3;
    let i = tab_of(app, id);
    let _ = app.tabs[i].scene.add_entity(document::EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(5.0, 5.0, 0.0),
    )));
    app.tabs[i].dirty = true;
}

/// Runs each save of Apply and hands its result to the app, as the window does.
fn run_saves(app: &mut OpenCADStudio, mut task: iced::Task<Message>) {
    for _ in 0..8 {
        if app.lifecycle.exit_requested || !app.pending.quit_list.applying {
            return;
        }
        let outcome = finished(task);
        task = app.on_save_finished(outcome);
    }
    panic!("Apply did not end");
}

#[test]
fn quitting_lists_only_unsaved_drawings_and_excludes_clean_and_new_tabs() {
    let scratch = Scratch::new("quit-list");
    let (mut app, _, ids) = app_with_three_drawings(&scratch);
    // Also open a brand-new unmodified drawing with no path on disk.
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let _ = app.request_quit_with_block_edits();
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
    assert!(app.quit_list_shown());
    let lines = app.quit_list_lines();
    // Only the two dirty drawings appear; clean `c.dxf` and untouched new tab are excluded.
    assert_eq!(lines.iter().map(|l| l.id).collect::<Vec<_>>(), vec![ids[0], ids[1]]);
    assert_eq!(
        states(&app),
        [
            State::Unsaved { save: true },
            State::Unsaved { save: true },
        ]
    );
    assert_eq!(lines[0].name, "a.dxf");
    assert_eq!(lines[0].folder, scratch.0.display().to_string());

    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Pick(ids[0], false)));
    assert_eq!(states(&app)[0], State::Unsaved { save: false });
    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::SaveAll));
    assert_eq!(states(&app)[0], State::Unsaved { save: true });
    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::DiscardAll));
    assert_eq!(states(&app)[1], State::Unsaved { save: false });

    // Cancel keeps everything open and forgets the choices.
    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Cancel));
    assert_ne!(app.active_modal, Some(ModalKind::Unsaved));
    assert!(!app.lifecycle.exit_requested);
    assert!(app.pending.quit_list.unticked.is_empty());
}

#[test]
fn apply_saves_the_ticked_drawings_and_drops_the_rest() {
    let scratch = Scratch::new("quit-list-apply");
    let (mut app, paths, ids) = app_with_three_drawings(&scratch);
    let before: Vec<_> = paths.iter().map(|p| std::fs::read(p).unwrap()).collect();
    add_line(&mut app, ids[0]);
    add_line(&mut app, ids[1]);
    let _ = app.request_quit_with_block_edits();
    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Pick(ids[1], false)));

    let task = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Apply));
    assert!(app.pending.quit_list.applying);
    assert_eq!(states(&app)[0], State::Saving);
    assert_eq!(states(&app)[1], State::Unsaved { save: false });
    run_saves(&mut app, task);

    assert!(app.lifecycle.exit_requested, "the app quits");
    assert_ne!(std::fs::read(&paths[0]).unwrap(), before[0], "a is saved");
    assert_eq!(std::fs::read(&paths[1]).unwrap(), before[1], "b keeps its file");
    assert_eq!(std::fs::read(&paths[2]).unwrap(), before[2], "c is untouched");
}

#[test]
fn discard_all_quits_without_writing() {
    let scratch = Scratch::new("quit-list-discard");
    let (mut app, paths, ids) = app_with_three_drawings(&scratch);
    add_line(&mut app, ids[0]);
    let before: Vec<_> = paths.iter().map(|p| std::fs::read(p).unwrap()).collect();
    let _ = app.request_quit_with_block_edits();
    // N answers for every drawing at once.
    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Discard));
    assert!(app.lifecycle.exit_requested);
    let after: Vec<_> = paths.iter().map(|p| std::fs::read(p).unwrap()).collect();
    assert_eq!(after, before);
}

#[test]
fn a_save_that_fails_during_apply_brings_the_list_back_marked() {
    let scratch = Scratch::new("quit-list-fail");
    let (mut app, _, ids) = app_with_three_drawings(&scratch);
    // `a` can no longer be written: its folder is a file now.
    let gone = scratch.0.join("gone");
    std::fs::write(&gone, b"not a folder").unwrap();
    let i = tab_of(&app, ids[0]);
    app.tabs[i].current_path = Some(gone.join("a.dxf"));
    let _ = app.request_quit_with_block_edits();
    let task = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Apply));
    run_saves(&mut app, task);

    assert!(!app.lifecycle.exit_requested, "the app stays open");
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
    assert!(!app.pending.quit_list.applying);
    assert_eq!(states(&app)[0], State::Failed { save: true });
    assert_eq!(states(&app)[1], State::Unsaved { save: true }, "b waits");
}

#[test]
fn saved_drawing_stays_listed_when_a_later_drawing_fails_during_apply() {
    let scratch = Scratch::new("quit-list-partial-save");
    let (mut app, _, ids) = app_with_three_drawings(&scratch);
    // `a` saves normally, `b` fails because its parent folder is a file.
    let gone = scratch.0.join("gone");
    std::fs::write(&gone, b"not a folder").unwrap();
    let b_idx = tab_of(&app, ids[1]);
    app.tabs[b_idx].current_path = Some(gone.join("b.dxf"));

    let _ = app.request_quit_with_block_edits();
    let task = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Apply));
    run_saves(&mut app, task);

    assert!(!app.lifecycle.exit_requested);
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
    assert!(!app.pending.quit_list.applying);
    // `a` stays visible as Saved, `b` shows Save failed, clean `c` stays excluded.
    let lines = app.quit_list_lines();
    assert_eq!(lines.iter().map(|l| l.id).collect::<Vec<_>>(), vec![ids[0], ids[1]]);
    assert_eq!(states(&app), [State::Saved, State::Failed { save: true }]);
}

#[test]
fn cancelling_save_as_during_quit_reopens_list_without_marking_failed() {
    let scratch = Scratch::new("quit-list-cancel-save-as");
    let mut app = app_with_untitled_drawing(&scratch);
    let _ = app.request_quit_with_block_edits();
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
    let _ = app.update(Message::UnsavedDialog(UnsavedDialogMsg::Apply));
    assert!(app.pending.quit_list.applying);

    // User cancels the OS Save-As dialog: list reopens, Apply stops, drawing is NOT marked failed.
    let _ = app.on_save_dialog_path_picked(None);
    assert_eq!(app.active_modal, Some(ModalKind::Unsaved));
    assert!(!app.pending.quit_list.applying);
    assert_eq!(states(&app), [State::Unsaved { save: true }]);
}

/// Adds a picture from the folder `plan_GIS` beside the drawing, and says as a
/// plugin that the folder belongs to the drawing.
fn add_picture_in_own_folder(app: &mut OpenCADStudio, scratch: &Scratch) {
    use document::objects::{XRecordEntry, XRecordValue};
    let picture = scratch.0.join("plan_GIS/photo.png");
    std::fs::create_dir_all(picture.parent().unwrap()).unwrap();
    std::fs::write(&picture, b"photo").unwrap();
    let i = app.active_tab;
    let image = document::entities::RasterImage::new(
        &picture.to_string_lossy(),
        document::types::Vector3::ZERO,
        40.0,
        20.0,
    );
    app.tabs[i].scene.add_entity(document::EntityType::RasterImage(Box::new(image)));
    let folder = XRecordEntry { code: 1, value: XRecordValue::String("plan_GIS".into()) };
    crate::app::plugin_host::HostSession::new(app, i)
        .create_xrecord(&["OCS_OWN_FOLDERS"], "GIS", vec![folder])
        .unwrap();
}

/// Where the open drawing reads its picture from.
fn picture_of(app: &OpenCADStudio) -> PathBuf {
    let document = &app.tabs[app.active_tab].scene.session.document;
    let picture = document.entities().find_map(|entity| match entity {
        document::EntityType::RasterImage(image) => Some(PathBuf::from(&image.file_path)),
        _ => None,
    });
    picture.expect("the drawing has a picture")
}

fn open(path: &Path) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(&serde_json::json!({"op": "open", "path": path}).to_string());
    app
}

#[test]
fn a_drawing_saved_elsewhere_works_without_the_folder_it_came_from() {
    for in_the_background in [true, false] {
        let scratch = Scratch::new("own-folder");
        let (mut app, _) = app_with_drawing_saved_as(&scratch, "dwg");
        add_picture_in_own_folder(&mut app, &scratch);
        let there = scratch.0.join("sent");
        std::fs::create_dir_all(&there).unwrap();
        let path = there.join("plan for the client.dwg");
        if in_the_background {
            let saved = save(&mut app, &path, SavePurpose::SaveAs);
            assert!(saved.result.is_ok(), "{:?}", saved.result);
            let _ = app.on_save_finished(saved);
        } else {
            app.automation_op(&serde_json::json!({"op": "save", "path": path}).to_string());
        }
        std::fs::remove_dir_all(scratch.0.join("plan_GIS")).unwrap();

        for app in [&app, &open(&path)] {
            assert_eq!(picture_of(app), there.join("plan_GIS/photo.png"), "{in_the_background}");
            assert!(picture_of(app).is_file());
        }
    }
}

#[test]
fn an_own_folder_that_cannot_go_along_is_said_in_the_window_and_stays_in_use() {
    let scratch = Scratch::new("own-folder-stays");
    let (mut app, _) = app_with_drawing_saved_as(&scratch, "dwg");
    add_picture_in_own_folder(&mut app, &scratch);
    let there = scratch.0.join("sent");
    std::fs::create_dir_all(there.join("plan_GIS/.photo.png.ocs-part")).unwrap();

    let saved = save(&mut app, &there.join("plan.dwg"), SavePurpose::SaveAs);
    let _ = app.on_save_finished(saved);

    assert_eq!(app.active_modal, Some(ModalKind::TraverseNotice));
    for app in [&app, &open(&there.join("plan.dwg"))] {
        assert!(picture_of(app).is_file(), "{:?}", picture_of(app));
    }
}

/// A program that does not search for moved files finds a picture only by the
/// path in the file.
#[test]
fn a_plain_save_names_a_picture_in_an_own_folder_by_its_place_beside_the_drawing() {
    for in_the_background in [true, false] {
        let scratch = Scratch::new("own-folder-plain");
        let (mut app, drawing) = app_with_drawing_saved_as(&scratch, "dwg");
        add_picture_in_own_folder(&mut app, &scratch);
        if in_the_background {
            let saved = save(&mut app, &drawing, SavePurpose::Manual);
            assert!(saved.result.is_ok(), "{:?}", saved.result);
            let _ = app.on_save_finished(saved);
        } else {
            app.automation_op(&serde_json::json!({"op": "save", "path": drawing}).to_string());
        }

        let written = crate::io::load_file(&drawing).unwrap();
        let named = written.objects.values().find_map(|object| match object {
            document::objects::ObjectType::ImageDefinition(picture) => Some(picture.file_name.clone()),
            _ => None,
        });
        assert_eq!(named.as_deref(), Some("plan_GIS/photo.png"), "{in_the_background}");
        assert!(picture_of(&app).is_file(), "the open drawing still shows it");
    }
}
