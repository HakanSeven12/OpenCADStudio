use super::*;

// #53: New/Copy/Delete must reload Table/MLine buffers (no stale edits
// into the fresh style), and cell text-style typos must not persist.
use crate::app::{OpenCADStudio, StyleKind};

#[test]
fn table_new_reloads_cell_buffers() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.table_style_dialog.ts_cell_height = "STALE_SENTINEL".to_string();
    let _ = app.style_new(StyleKind::Table);
    assert_ne!(
        app.table_style_dialog.ts_cell_height, "STALE_SENTINEL",
        "buffers must reload from the fresh style"
    );
}

/// The names of the drawing's table and multiline styles.
fn table_and_mline_style_names(app: &OpenCADStudio) -> Vec<String> {
    use document::objects::ObjectType;
    let mut names: Vec<String> = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .objects
        .values()
        .filter_map(|object| match object {
            ObjectType::TableStyle(style) => Some(format!("table {}", style.name)),
            ObjectType::MLineStyle(style) => Some(format!("mline {}", style.name)),
            _ => None,
        })
        .collect();
    names.sort();
    names
}

/// Every way to make a table or multiline style gives one the file keeps.
#[test]
fn new_and_copied_table_and_mline_styles_survive_save_and_open() {
    for extension in ["dxf", "dwg"] {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.run_command_line("TABLESTYLE NEW LEDGER");
        let _ = app.run_command_line("MLSTYLE NEW RAILS");
        let _ = app.style_new(StyleKind::Table);
        let _ = app.style_new(StyleKind::MLine);
        let _ = app.style_copy(StyleKind::Table);
        let _ = app.style_copy(StyleKind::MLine);
        app.rename_style_storage(StyleKind::Table, "LEDGER", "BOOK");
        app.rename_style_storage(StyleKind::MLine, "RAILS", "FENCE");
        let made = table_and_mline_style_names(&app);
        assert!(made.len() >= 8, "{extension}: the styles were not all made: {made:?}");
        assert!(made.contains(&"table BOOK".to_owned()) && made.contains(&"mline FENCE".to_owned()));

        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join(format!("styles.{extension}"));
        let path = path.to_string_lossy().to_string();
        let saved = app.automation_op(&serde_json::json!({"op":"save","path":path}).to_string());
        assert_eq!(saved["ok"], true, "{extension}: the save reported success: {saved}");
        let mut reopened = OpenCADStudio::new_for_test();
        let opened = reopened.automation_op(&serde_json::json!({"op":"open","path":path}).to_string());
        assert_eq!(opened["ok"], true, "{extension}: the open reported success: {opened}");

        assert_eq!(table_and_mline_style_names(&reopened), made, "{extension}");
    }
}
