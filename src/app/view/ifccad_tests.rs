use super::*;
#[cfg(not(target_arch = "wasm32"))]
use crate::app::{SaveContinuation, SavePurpose};
use iced::Task;
use crate::ui::messages::SaveWarningMsg;

#[test]
fn ifccad_format_label_prefers_ifccad_and_keeps_legacy_selection() {
    let options = crate::io::save_format_options();
    assert!(options.contains(&"IFCCAD".to_string()));
    assert!(!options.contains(&"IFCX".to_string()));
    for label in ["IFCCAD", "IFCX", "ifccad"] {
        assert_eq!(crate::io::parse_save_format(label).0, "ifccad");
        assert_eq!(crate::io::canonical_save_format(label), "IFCCAD");
    }
    assert_eq!(document::Format::name(&document::Ifccad), "IFCCAD");
}

#[cfg(not(target_arch = "wasm32"))]
fn save(app: &mut OpenCADStudio, tab: usize, ext: &str, purpose: SavePurpose) -> Task<Message> {
    let path = std::env::temp_dir().join(format!(
        "ocs-ifccad-alpha-{}-{}.{ext}",
        std::process::id(),
        app.tabs[tab].id
    ));
    app.queue_native_save(
        tab,
        crate::app::NativeSave {
            path,
            version: document::DxfVersion::AC1032,
            purpose,
            continuation: SaveContinuation::None,
            set_current_path: false,
            check_external_change: false,
        },
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn ask_alpha(app: &mut OpenCADStudio, tab: usize, purpose: SavePurpose) -> Task<Message> {
    let task = save(app, tab, "ifccad", purpose);
    if app.active_modal == Some(crate::app::ModalKind::ConversionLoss) {
        // OCS's initial scene can contain separately diagnosed converter losses.
        app.update(Message::SaveWarning(SaveWarningMsg::ConversionLossProceed))
    } else {
        task
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn ifccad_first_interactive_save_waits_for_alpha_consent() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    let _ = ask_alpha(&mut app, 0, SavePurpose::Manual);
    assert!(
        app.active_modal.is_some(),
        "first IFCCAD save must wait for consent"
    );
    assert!(app.modal_title().contains("IFCCAD"));
    assert!(
        app.file_jobs.active_save_jobs.is_empty(),
        "must not start writing before consent"
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn ifccad_alpha_cancel_does_not_acknowledge_the_warning() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    let _ = ask_alpha(&mut app, 0, SavePurpose::SaveAs);
    let _ = app.update(Message::CloseModal);
    assert_eq!(app.active_modal, None);
    let _ = ask_alpha(&mut app, 0, SavePurpose::Manual);
    assert!(
        app.active_modal.is_some(),
        "cancel must ask again on the next save"
    );
    assert!(app.file_jobs.active_save_jobs.is_empty());
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn ifccad_consent_belongs_to_the_saved_tab_and_includes_conversion_losses() {
    use crate::app::ModalKind;
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    let _ = ask_alpha(&mut app, 0, SavePurpose::Manual);
    assert_eq!(app.active_modal, Some(ModalKind::IfccadAlphaWarning));
    app.push_test_document();
    app.active_tab = 1;
    let task = app.update(Message::SaveWarning(SaveWarningMsg::IfccadAlphaProceed));
    use iced::futures::StreamExt;
    if let Some(mut stream) = iced_runtime::task::into_stream(task) {
        while let Some(action) = iced::futures::executor::block_on(stream.next()) {
            if let iced_runtime::Action::Output(message) = action {
                let _ = app.update(message);
            }
        }
    }
    let path = std::env::temp_dir().join(format!(
        "ocs-ifccad-alpha-{}-{}.ifccad",
        std::process::id(),
        app.tabs[0].id
    ));
    crate::io::load_file(&path).expect("accepted save reopens through production reader");
    std::fs::remove_file(&path).unwrap();
    app.tabs[0]
        .scene
        .session.document
        .add_entity(document::EntityType::Face3D(Box::new(document::entities::Face3D::new(
            document::types::Vector3::ZERO,
            document::types::Vector3::UNIT_X,
            document::types::Vector3::UNIT_Y,
            document::types::Vector3::ZERO,
        ))))
        .unwrap();
    let _ = save(&mut app, 0, "ifcx", SavePurpose::Manual);
    assert!(app.tabs[0].ifccad_alpha_acknowledged);
    assert!(!app.tabs[1].ifccad_alpha_acknowledged);
    assert_eq!(app.active_modal, Some(ModalKind::IfccadAlphaWarning));
    assert!(app
        .save_warnings.conversion_losses
        .iter()
        .any(|loss| loss.to_ascii_lowercase().contains("3dface")));
    assert!(!app.save_warnings.conversion_loss_allowed);
    let _ = app.update(Message::CloseModal);
    let _ = ask_alpha(&mut app, 1, SavePurpose::Manual);
    assert_eq!(app.active_modal, Some(ModalKind::IfccadAlphaWarning));
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn ifccad_alpha_does_not_interrupt_headless_autosave_or_dwg() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = save(&mut app, 0, "ifcx", SavePurpose::Manual);
    assert_ne!(
        app.active_modal,
        Some(crate::app::ModalKind::IfccadAlphaWarning)
    );
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    let _ = save(&mut app, 0, "ifcx", SavePurpose::Autosave);
    assert_ne!(
        app.active_modal,
        Some(crate::app::ModalKind::IfccadAlphaWarning)
    );
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    let _ = save(&mut app, 0, "dwg", SavePurpose::Manual);
    assert_ne!(
        app.active_modal,
        Some(crate::app::ModalKind::IfccadAlphaWarning)
    );
}

#[test]
fn ifccad_alpha_buttons_are_visible_and_emit_separate_actions() {
    let _guard = crate::headless_ui_lock();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            for with_losses in [false, true] {
                let mut app = OpenCADStudio::new_for_test();
                app.active_modal = Some(crate::app::ModalKind::IfccadAlphaWarning);
                if with_losses {
                    app.save_warnings.conversion_losses = vec!["One unsupported entity".into(); 4];
                }
                let title = app.modal_title();
                let mut ui = iced_test::Simulator::with_size(
                    iced::Settings::default(),
                    (640., 480.),
                    crate::ui::modal::modal(
                        Space::new().width(Fill).height(Fill),
                        &title,
                        app.modal_content().unwrap(),
                        Message::CloseModal,
                        iced::Vector::ZERO,
                        crate::ui::modal::ModalOptions::STANDARD,
                    ),
                );
                if with_losses {
                    assert!(ui
                        .find("• One unsupported entity (×4)")
                        .unwrap()
                        .visible_bounds()
                        .is_some());
                }
                for label in [t!("Save").into_owned(), t!("Cancel").into_owned()] {
                    assert!(ui.find(label.as_str()).unwrap().visible_bounds().is_some());
                    ui.click(label.as_str()).unwrap();
                }
                let messages: Vec<_> = ui.into_messages().collect();
                assert!(messages
                    .iter()
                    .any(|m| matches!(m, Message::SaveWarning(SaveWarningMsg::IfccadAlphaProceed))));
                assert!(messages.iter().any(|m| matches!(m, Message::CloseModal)));
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn ifccad_storage_dialog_defaults_are_editable_and_cancel_is_local() {
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(check_storage_dialog)
        .unwrap()
        .join()
        .unwrap();
}

fn check_storage_dialog() {
    use document::ifccad::{IfccadEncoding, IfccadStorage};
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.update(Message::Save(SaveMsg::As));
    let _ = app.update(Message::Save(SaveMsg::DialogFormatChanged("IFCCAD".into())));
    assert_eq!(app.save_dialog.ifccad_storage, ocs_save::NEW_IFCCAD_STORAGE);
    assert!(app.save_dialog.save_dialog_filename.ends_with(".ifccad"));
    {
        let title = app.modal_title();
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            (640., 480.),
            crate::ui::modal::modal(
                Space::new().width(Fill).height(Fill),
                &title,
                app.modal_content().unwrap(),
                Message::CloseModal,
                iced::Vector::ZERO,
                crate::ui::modal::ModalOptions::STANDARD,
            ),
        );
        let label = crate::tr!("ifccad-ui", "encoding").to_string();
        assert!(ui.find(label.as_str()).unwrap().visible_bounds().is_some());
        let save = t!("Save").into_owned();
        assert!(ui.find(save.as_str()).unwrap().visible_bounds().is_some());
    }
    let _ = app.update(Message::Save(SaveMsg::DialogIfccadCbor(false)));
    let _ = app.update(Message::Save(SaveMsg::DialogIfccadCompression(false)));
    let plain = IfccadStorage {
        encoding: IfccadEncoding::Json,
        compressed: false,
    };
    assert_eq!(app.save_dialog.ifccad_storage, plain);
    let _ = app.update(Message::Save(SaveMsg::DialogCancel));
    #[cfg(target_arch = "wasm32")]
    assert!(app.save_dialog.pending_storage.is_empty());
    let _ = app.update(Message::Save(SaveMsg::As));
    assert_eq!(app.save_dialog.ifccad_storage, ocs_save::NEW_IFCCAD_STORAGE);
    let _ = app.update(Message::Save(SaveMsg::DialogCancel));
    let mut session = ocs_save::IfccadSession::default();
    session.set_storage(plain);
    app.tabs[0].ifccad_session = Some(session);
    app.tabs[0].current_path = Some("drawing.ifccad".into());
    let _ = app.update(Message::Save(SaveMsg::As));
    assert_eq!(app.save_dialog.ifccad_storage, plain);
    let _ = app.update(Message::Save(SaveMsg::DialogIfccadCompression(true)));
    let _ = app.update(Message::Save(SaveMsg::DialogCancel));
    assert_eq!(
        app.tabs[0].ifccad_session.as_ref().unwrap().storage(),
        Some(plain)
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ifccad_storage_follows_the_confirmed_save_and_a_subsequent_manual_write() {
    use document::ifccad::{load_ifccad_drawing, IfccadEncoding, IfccadStorage};
    fn settle(app: &mut OpenCADStudio, task: iced::Task<Message>) {
        app.drive_headless_task(task).unwrap();
        if app.pending.pending_conversion_save.is_some() {
            let confirm = app.on_conversion_loss_proceed();
            app.drive_headless_task(confirm).unwrap();
        }
        if app.pending.pending_ifccad_alpha_save.is_some() {
            let consent = app.on_ifccad_alpha_proceed();
            app.drive_headless_task(consent).unwrap();
        }
        assert!(app.file_jobs.active_save_jobs.is_empty());
    }
    let dir = std::env::temp_dir().join(format!(
        "ifccad-storage-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir(&dir).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.prefs.backup_on_save = true;
    let _ = app.update(Message::Save(SaveMsg::As));
    let _ = app.update(Message::Save(SaveMsg::DialogFormatChanged("IFCCAD".into())));
    let _ = app.close_save_dialog_window();
    let _ = app.on_save_dialog_path_picked(None);
    assert!(app.tabs[0].current_path.is_none());
    assert!(app.tabs[0].ifccad_session.as_ref().and_then(ocs_save::IfccadSession::storage).is_none());
    for encoding in [IfccadEncoding::Cbor, IfccadEncoding::Json] {
        for compressed in [true, false] {
            let choice = IfccadStorage {
                encoding,
                compressed,
            };
            let path = dir.join(format!("{encoding:?}-{compressed}.ifccad"));
            let _ = app.update(Message::Save(SaveMsg::As));
            let _ = app.update(Message::Save(SaveMsg::DialogFormatChanged("IFCCAD".into())));
            let _ = app.update(Message::Save(SaveMsg::DialogIfccadCbor(
                encoding == IfccadEncoding::Cbor,
            )));
            let _ = app.update(Message::Save(SaveMsg::DialogIfccadCompression(compressed)));
            let _ = app.close_save_dialog_window();
            let task = app.on_save_dialog_path_picked(Some(path.clone()));
            // The pending choice must survive the warning and a changed dialog.
            app.save_dialog.ifccad_storage.compressed = !compressed;
            settle(&mut app, task);
            assert_eq!(app.tabs[0].current_path.as_ref(), Some(&path));
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(load_ifccad_drawing(&bytes).unwrap().storage(), choice);
            assert_eq!(
                app.tabs[0].ifccad_session.as_ref().unwrap().storage(),
                Some(choice)
            );
            let task = app.on_save_file();
            settle(&mut app, task);
            let saved = std::fs::read(&path).unwrap();
            assert_eq!(load_ifccad_drawing(&saved).unwrap().storage(), choice);
            let backup = path.with_extension("bak");
            assert_eq!(crate::io::sniff_dwg_or_dxf(&backup), "ifccad");
            assert_eq!(std::fs::read(backup).unwrap(), bytes);
        }
    }
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ifccad_save_dialog_ignores_stale_previews_and_only_asks_about_new_losses() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.open_save_dialog_window(0);
    let select = |name: &str| Message::Save(SaveMsg::DialogFormatChanged(name.into()));
    let _ = app.update(select("IFCCAD"));
    let old = app.save_dialog.preview.request;
    assert!(app.save_dialog.preview.pending);
    let _ = app.update(Message::Save(SaveMsg::DialogConfirm));
    assert!(!app.save_dialog.preview.confirmed);
    let _ = app.update(select("DWG 2018"));
    let _ = app.update(Message::Save(SaveMsg::DialogPreviewReady(old, Err("stale".into()))));
    assert!(app.save_dialog.preview.error.is_none());
    let add_loss = |app: &mut OpenCADStudio| {
        app.tabs[0].scene.session.document.add_entity(document::EntityType::Face3D(
            Box::new(document::entities::Face3D::new(
                document::types::Vector3::ZERO, document::types::Vector3::UNIT_X,
                document::types::Vector3::UNIT_Y, document::types::Vector3::ZERO,
            )),
        )).unwrap();
        app.tabs[0].edit_revision += 1;
    };
    add_loss(&mut app);
    let preview = app.update(select("IFCCAD"));
    app.drive_headless_task(preview).unwrap();
    assert!(!app.save_dialog.preview.pending);
    assert!(app.save_dialog.preview.losses.iter().any(|m| m.to_lowercase().contains("3dface")));
    let dir = std::env::temp_dir().join(format!("ocs-preview-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("loss.ifccad");
    let _ = app.update(Message::Save(SaveMsg::DialogConfirm));
    let _ = app.on_save_dialog_path_picked(None);
    assert!(!app.tabs[0].ifccad_alpha_acknowledged);
    assert!(app.tabs[0].saved_review.is_none());
    let preview = app.open_save_dialog_window(0);
    drop(preview);
    let preview = app.update(select("IFCCAD"));
    app.drive_headless_task(preview).unwrap();
    let _ = app.update(Message::Save(SaveMsg::DialogConfirm));
    let save = app.on_save_dialog_path_picked(Some(path.clone()));
    assert!(app.pending.pending_conversion_save.is_none());
    app.drive_headless_task(save).unwrap();
    assert!(app.tabs[0].ifccad_alpha_acknowledged);
    assert_eq!(app.tabs[0].current_path.as_ref(), Some(&path));
    crate::io::load_file(&path).unwrap();
    let again = app.on_save_file();
    assert!(app.pending.pending_conversion_save.is_none());
    app.drive_headless_task(again).unwrap();
    let original = std::fs::read(&path).unwrap();
    add_loss(&mut app);
    let _ = app.on_save_file();
    assert!(app.pending.pending_conversion_save.is_some());
    assert!(app.save_warnings.conversion_losses.iter().all(|m| m.to_lowercase().contains("3dface")));
    assert_eq!(std::fs::read(&path).unwrap(), original);
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}
