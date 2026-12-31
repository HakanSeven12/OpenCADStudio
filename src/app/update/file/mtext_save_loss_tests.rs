use super::*;

use crate::app::OpenCADStudio;
use crate::io::MTextTargetLoss::{BoxHeight, Columns};
use document::{DxfVersion, EntityType};

/// A tab holding one MTEXT with columns and a defined box height.
fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(1));
    app.active_tab = 1;
    let mut text =
        document::entities::MText::with_value("rich", document::types::Vector3::new(0., 0., 0.));
    text.column_data.column_type = 1;
    text.column_data.column_count = 2;
    text.rectangle_height = Some(30.);
    app.tabs[1]
        .scene
        .session.document
        .add_entity(EntityType::MText(Box::new(text)))
        .unwrap();
    app
}

fn save(app: &mut OpenCADStudio, name: &str, version: DxfVersion) {
    let dir = std::env::temp_dir().join(format!("ocs_mtext_loss_{}", std::process::id()));
    let _ = app.queue_native_save(
        1,
        crate::app::NativeSave {
            path: dir.join(name),
            version,
            purpose: crate::app::SavePurpose::SaveAs,
            continuation: crate::app::SaveContinuation::None,
            set_current_path: true,
            check_external_change: true,
        },
    );
}

#[test]
fn an_older_dwg_target_asks_before_dropping_mtext_data() {
    let mut app = app();
    save(&mut app, "old.dwg", DxfVersion::AC1018);
    assert_eq!(
        app.active_modal,
        Some(crate::app::ModalKind::ConversionLoss)
    );
    assert_eq!(
        app.save_warnings.conversion_losses,
        vec![Columns.message(1), BoxHeight.message(1)]
    );
    assert_eq!(
        app.pending.pending_conversion_save
            .as_ref()
            .map(crate::app::PendingConversionSave::format_name)
            .as_deref(),
        Some("DWG 2004")
    );
}

#[test]
fn an_older_dxf_target_asks_before_dropping_mtext_columns() {
    let mut app = app();
    save(&mut app, "old.dxf", DxfVersion::AC1018);
    assert_eq!(app.save_warnings.conversion_losses, vec![Columns.message(1)]);
    assert_eq!(
        app.pending.pending_conversion_save
            .as_ref()
            .map(crate::app::PendingConversionSave::format_name)
            .as_deref(),
        Some("DXF 2004")
    );
}

#[test]
fn drawing_properties_and_mtext_losses_share_one_question() {
    let mut app = app();
    app.tabs[1].scene.session.document.summary_info.title = "Title".into();
    save(&mut app, "r2000.dwg", DxfVersion::AC1015);
    assert_eq!(
        app.save_warnings.conversion_losses,
        vec![
            crate::tr!("dwgprops-dialog", "save-loss", format = "DWG", count = "1"),
            Columns.message(1),
            BoxHeight.message(1),
        ]
    );
}

#[test]
fn dwg_and_dxf_2018_keep_it_all_and_never_ask() {
    for (name, version) in [
        ("new.dwg", DxfVersion::AC1032),
        ("new.dxf", DxfVersion::AC1032),
    ] {
        let mut app = app();
        save(&mut app, name, version);
        assert_ne!(
            app.active_modal,
            Some(crate::app::ModalKind::ConversionLoss),
            "{name}"
        );
        assert!(app.pending.pending_conversion_save.is_none(), "{name}");
    }
}

#[test]
fn save_dialog_reviews_version_losses_before_location_and_remembers_only_completed_writes() {
    use crate::ui::messages::SaveMsg;
    let mut app = app();
    let _ = app.open_save_dialog_window(1);
    let select = |name: &str| Message::Save(SaveMsg::DialogFormatChanged(name.into()));
    let _ = app.update(select("DXF 2018"));
    assert!(app.save_dialog.preview.losses.is_empty());
    let _ = app.update(select("DXF 2004"));
    assert_eq!(app.save_dialog.preview.losses, [Columns.message(1)]);
    assert_eq!(app.save_dialog.cad_version, "2004");
    let _ = app.update(select("DWG 2004"));
    assert_eq!(app.save_dialog.preview.losses, [Columns.message(1), BoxHeight.message(1)]);
    let _ = app.update(select("DXF 2004"));
    let dir = std::env::temp_dir().join(format!("ocs-dxf-review-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("columns.dxf");
    // Discard the OS dialog task and supply its answer as the platform would.
    let _ = app.update(Message::Save(SaveMsg::DialogConfirm));
    let task = app.on_save_dialog_path_picked(Some(path.clone()));
    assert!(app.pending.pending_conversion_save.is_none());
    app.drive_headless_task(task).unwrap();
    assert_eq!(app.tabs[1].current_path.as_ref(), Some(&path));
    crate::io::load_file(&path).unwrap();
    let again = app.on_save_file();
    assert!(app.pending.pending_conversion_save.is_none());
    app.drive_headless_task(again).unwrap();
    let _ = app.queue_native_save(
        1,
        crate::app::NativeSave {
            path: dir.join("different.dxf"),
            version: DxfVersion::AC1018,
            purpose: crate::app::SavePurpose::SaveAs,
            continuation: crate::app::SaveContinuation::None,
            set_current_path: true,
            check_external_change: true,
        },
    );
    assert_eq!(app.save_warnings.conversion_losses, [Columns.message(1)]);
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}
