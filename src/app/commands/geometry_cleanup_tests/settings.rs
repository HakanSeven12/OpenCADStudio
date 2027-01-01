//! The Settings dialog and its files.

use super::*;

/// A folder of its own for each test that writes files.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ocs-gcs-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_settings_dialog_opens_with_the_proposed_tolerances() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    assert_eq!(
        app.active_modal,
        Some(crate::app::ModalKind::GeometryCleanupSettings)
    );
    let dialog = app.palettes.geometry_cleanup.dialog.as_ref().expect("the dialog");
    assert_eq!(dialog.rows.len(), 3);
    assert!((dialog.proposed.expect("proposed at once") - 0.5198).abs() < 1e-9);
    assert_eq!(
        dialog.parsed(),
        Some(CleanupSettings::proposed(0.5198)),
        "the boxes hold the proposed tolerance"
    );
}

#[test]
fn scan_saves_the_settings_and_scans_the_drawing() {
    // No scan before: Scan scans all of model space.
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsRemove(EndErrorKind::Undershoot),
    );
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    assert!(app.palettes.geometry_cleanup.dialog.is_none() && app.active_modal.is_none());
    assert!(app.palettes.geometry_cleanup.show, "the palette shows the result");
    let saved = app.palettes.geometry_cleanup.settings.as_ref().expect("saved");
    assert_eq!(saved.tolerance(EndErrorKind::Undershoot), None);
    let mut kinds: Vec<ErrorType> = findings(&app).iter().map(|f| f.kind).collect();
    kinds.sort();
    assert_eq!(kinds, [ErrorType::Gap, ErrorType::Overshoot]);
}

#[test]
fn scan_rescans_the_objects_of_the_last_scan() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    // A line 0.2 short of a second wall, not in the first scan.
    let extra = line(&mut app, [100.0, 0.0], [109.8, 0.0]);
    let _wall = line(&mut app, [110.0, -100.0], [110.0, 100.0]);
    scan(&mut app, &objects);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    assert!(
        !findings(&app).iter().any(|f| f.handle == extra),
        "only the objects of the last scan"
    );
    assert_eq!(findings(&app).len(), 3);
}

#[test]
fn scan_waits_for_tolerances_that_are_numbers() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, "abc".into()),
    );
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    assert!(app.palettes.geometry_cleanup.dialog.is_some());
    assert!(app.palettes.geometry_cleanup.settings.is_none());
}

#[test]
fn cancel_changes_nothing() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsRemove(EndErrorKind::Gap),
    );
    settings_msg(&mut app, GeometryCleanupMsg::SettingsCancel);
    assert!(app.palettes.geometry_cleanup.dialog.is_none() && app.active_modal.is_none());
    assert!(app.palettes.geometry_cleanup.settings.is_none());
    assert!(app.palettes.geometry_cleanup.scan.is_none());
}

#[test]
fn the_proposed_tolerance_is_put_in_the_box_and_a_removed_type_can_be_added_back() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, "1".into()),
    );
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsUseProposed(EndErrorKind::Gap),
    );
    let gap = |app: &OpenCADStudio| {
        let dialog = app.palettes.geometry_cleanup.dialog.as_ref().unwrap();
        dialog.parsed().unwrap().tolerance(EndErrorKind::Gap)
    };
    assert_eq!(gap(&app), Some(0.5198));
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsRemove(EndErrorKind::Overshoot),
    );
    assert_eq!(
        app.palettes.geometry_cleanup.dialog.as_ref().unwrap().removed(),
        [EndErrorKind::Overshoot]
    );
    assert_eq!(
        shown_kinds(&app),
        [EndErrorKind::Gap, EndErrorKind::Undershoot]
    );
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsAdd(EndErrorKind::Overshoot),
    );
    assert_eq!(
        shown_kinds(&app),
        [
            EndErrorKind::Gap,
            EndErrorKind::Overshoot,
            EndErrorKind::Undershoot
        ]
    );
    let dialog = app.palettes.geometry_cleanup.dialog.as_ref().unwrap();
    assert_eq!(
        dialog.parsed().unwrap().tolerance(EndErrorKind::Overshoot),
        Some(0.5198)
    );
}

#[test]
fn import_reads_a_full_file_and_export_writes_its_angle_rows_back() {
    let dir = scratch("import-export");
    let source = dir.join("test.gcs");
    std::fs::write(&source, SAMPLE_GCS).unwrap();
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsImported(source.clone()),
    );
    let dialog = app.palettes.geometry_cleanup.dialog.as_ref().unwrap();
    assert_eq!(dialog.rows[0].1, "0.4");
    let angles = dialog.opened.angle_tolerances();
    assert_eq!(angles.absolute.len() + angles.relative.len(), 4);
    assert_eq!(
        dialog.file.as_deref(),
        Some(source.display().to_string().as_str())
    );
    let target = dir.join("out.gcs");
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsExportTo(target.clone()),
    );
    let written = std::fs::read_to_string(&target).unwrap();
    assert_eq!(
        CleanupSettings::parse_gcs(&written).unwrap(),
        CleanupSettings::parse_gcs(SAMPLE_GCS).unwrap()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_that_cannot_be_read_changes_nothing() {
    let dir = scratch("unreadable");
    let broken = dir.join("broken.gcs");
    std::fs::write(&broken, "not json").unwrap();
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    let before = app.palettes.geometry_cleanup.dialog.as_ref().unwrap().parsed();
    for path in [dir.join("missing.gcs"), broken] {
        let errors = app.command_line.history.len();
        settings_msg(&mut app, GeometryCleanupMsg::SettingsImported(path));
        assert_eq!(
            app.palettes.geometry_cleanup.dialog.as_ref().unwrap().parsed(),
            before
        );
        assert!(app.command_line.history.len() > errors, "an error is shown");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn scan_with_no_types_finds_nothing() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    for kind in [
        EndErrorKind::Gap,
        EndErrorKind::Overshoot,
        EndErrorKind::Undershoot,
    ] {
        settings_msg(&mut app, GeometryCleanupMsg::SettingsRemove(kind));
    }
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    assert!(app.palettes.geometry_cleanup.scan.is_some());
    assert!(findings(&app).is_empty());
}

#[test]
fn scan_from_another_tab_scans_the_current_drawing() {
    let (mut app, _) = app();
    let first = errors_drawing(&mut app);
    scan(&mut app, &first[..1]);
    app.push_test_document();
    app.active_tab = app.tabs.len() - 1;
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    let scan = app.palettes.geometry_cleanup.scan.as_ref().unwrap();
    assert_eq!(scan.tab, app.tabs[i].id);
    assert_eq!(scan.findings.len(), 3);
}

#[test]
fn a_tolerance_too_large_to_keep_disables_scan() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, "1e303".into()),
    );
    assert_eq!(app.palettes.geometry_cleanup.dialog.as_ref().unwrap().parsed(), None);
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    assert!(app.palettes.geometry_cleanup.settings.is_none());
}

#[test]
fn a_profile_with_settings_that_cannot_be_read_keeps_the_rest() {
    let json = r#"{"show_command_history": true,
        "geometry_cleanup": {"tolerances": [{"name": "gap", "tolerance": null}]}}"#;
    let loaded: crate::app::config::AppConfig = serde_json::from_str(json).unwrap();
    assert!(
        loaded.show_command_history,
        "the rest of the profile is kept"
    );
    assert_eq!(loaded.geometry_cleanup, None);
}

#[test]
fn the_proposed_tolerance_has_at_most_six_decimals() {
    // Lengths 1, 1 and 2: the mean is 4/3, 1% of it 0.013333...
    let (mut app, _) = app();
    let a = line(&mut app, [0.0, 0.0], [1.0, 0.0]);
    let b = line(&mut app, [0.0, 5.0], [1.0, 5.0]);
    let c = line(&mut app, [0.0, 9.0], [2.0, 9.0]);
    scan(&mut app, &[a, b, c]);
    let tolerances = app.palettes.geometry_cleanup.scan.as_ref().unwrap().tolerances;
    assert_eq!(tolerances.gap, Some(0.013333));
}

#[test]
fn a_typed_tolerance_changes_only_its_own_type() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, "0.25".into()),
    );
    let parsed = app
        .palettes.geometry_cleanup
        .dialog
        .as_ref()
        .unwrap()
        .parsed()
        .unwrap();
    assert_eq!(parsed.tolerance(EndErrorKind::Gap), Some(0.25));
    assert_eq!(parsed.tolerance(EndErrorKind::Overshoot), Some(0.5198));
    assert_eq!(parsed.tolerance(EndErrorKind::Undershoot), Some(0.5198));
}
